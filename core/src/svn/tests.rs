// Integration tests against throw-away repositories (svnadmin create -> checkout).
// Skipped when svn / svnadmin are not installed.

use std::path::{Path, PathBuf};
use std::process::Command;

use super::net::{Credentials, NetSession};
use super::operations as ops;
use super::store;

static COUNTER: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);

fn have(tool: &str) -> bool {
    Command::new(tool).arg("--version").output().is_ok()
}

fn tools_available() -> bool {
    let ok = have("svn") && have("svnadmin");
    if !ok {
        eprintln!("skipping: svn / svnadmin not available");
    }
    ok
}

struct Fixture {
    root: PathBuf,
    url: String,
}

impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.root);
    }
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

impl Fixture {
    fn new() -> Self {
        let root = std::env::temp_dir().join(format!(
            "opensvn-m1-{}-{}-{}",
            std::process::id(),
            COUNTER.fetch_add(1, std::sync::atomic::Ordering::SeqCst),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir_all(&root).unwrap();
        let repo = root.join("repo");
        let created = Command::new("svnadmin").arg("create").arg(&repo).output().unwrap();
        assert!(created.status.success(), "{}", String::from_utf8_lossy(&created.stderr));
        Fixture { url: format!("file://{}", repo.to_str().unwrap()), root }
    }

    fn checkout(&self, name: &str) -> String {
        let wc = self.root.join(name);
        svn(&["checkout", &self.url, wc.to_str().unwrap()], &self.root);
        wc.to_str().unwrap().to_string()
    }

    /// A working copy with committed files and an up-to-date base revision.
    fn seeded(&self, name: &str, files: &[(&str, &str)]) -> String {
        let wc = self.checkout(name);
        let wc_path = Path::new(&wc);
        for (file, content) in files {
            std::fs::write(wc_path.join(file), content).unwrap();
            svn(&["add", file], wc_path);
        }
        svn(&["commit", "-m", "seed"], wc_path);
        svn(&["update"], wc_path);
        wc
    }
}

fn none() -> NetSession {
    NetSession::none()
}

fn s(items: &[&str]) -> Vec<String> {
    items.iter().map(|i| i.to_string()).collect()
}

#[tokio::test]
async fn update_reports_conflicts_and_incoming_count_before_it() {
    if !tools_available() {
        return;
    }
    let fx = Fixture::new();
    let a = fx.seeded("a", &[("f.txt", "one\n"), ("other.txt", "x\n")]);
    let b = fx.checkout("b");
    std::fs::write(Path::new(&a).join("f.txt"), "from A\n").unwrap();
    svn(&["commit", "-m", "A edits"], Path::new(&a));
    std::fs::write(Path::new(&b).join("f.txt"), "from B local\n").unwrap();

    let incoming = ops::incoming_count(&b, &none()).await.unwrap();
    assert_eq!((incoming.base, incoming.head, incoming.count), (1, 2, 1));

    let mut lines = Vec::new();
    let result = ops::update(&b, None, &none(), None, |l| lines.push(l.to_string())).await.unwrap();
    assert_eq!(result.revision, 2);
    assert_eq!(result.conflicts, vec!["f.txt".to_string()]);
    assert!(result.changed >= 1);
    assert!(lines.iter().any(|l| l.starts_with("C ") && l.contains("f.txt")), "{lines:?}");

    // Up to date: no error, count 0.
    let up_to_date = ops::incoming_count(&b, &none()).await.unwrap();
    assert_eq!((up_to_date.base, up_to_date.head, up_to_date.count), (2, 2, 0));
}

#[test]
fn parse_update_output_variants() {
    let out = "Updating '.':\nU    a.txt\nA    dir\nA    dir/b.txt\nD    gone.txt\nG    merged.txt\n C   props.txt\nC    c.txt\nSkipped 'x'\nUpdated to revision 7.\nSummary of conflicts:\n  Text conflicts: 1\n";
    let r = ops::parse_update_output(out);
    assert_eq!(r.revision, 7);
    assert_eq!(r.changed, 7);
    assert_eq!(r.conflicts, vec!["props.txt".to_string(), "c.txt".to_string()]);
    let r = ops::parse_update_output("Updating '.':\nAt revision 3.\n");
    assert_eq!((r.revision, r.changed), (3, 0));
}

#[tokio::test]
async fn commit_only_selected_files_with_chinese_message() {
    if !tools_available() {
        return;
    }
    let fx = Fixture::new();
    let wc = fx.seeded("wc", &[("a.txt", "a\n"), ("b.txt", "b\n"), ("中文.txt", "c\n")]);
    for f in ["a.txt", "b.txt", "中文.txt"] {
        std::fs::write(Path::new(&wc).join(f), "changed\n").unwrap();
    }
    let message = "修复：提交说明含中文\n第二行 & \"引号\"";
    let mut seen = Vec::new();
    let result = ops::commit(&wc, &s(&["a.txt", "中文.txt"]), message, &none(), |p| seen.push(p))
        .await
        .unwrap();
    assert_eq!(result.revision, 2);
    // Real progress: both files prepared, both contents transmitted, then finalize.
    let prepared: Vec<_> = seen.iter().filter(|p| p.phase == "prepare").collect();
    assert_eq!(prepared.last().map(|p| (p.done, p.total)), Some((2, 2)));
    assert!(prepared.iter().any(|p| p.line == "中文.txt"), "{seen:?}");
    let sent = seen.iter().rev().find(|p| p.phase == "transmit").expect("transmit progress");
    assert_eq!((sent.done, sent.total), (2, 2));
    assert_eq!(seen.last().map(|p| p.phase), Some("finalize"));

    let status = ops::status(&wc).await.unwrap();
    assert_eq!(status.len(), 1);
    assert_eq!((status[0].path.as_str(), status[0].status_code.as_str()), ("b.txt", "modified"));

    let log = svn(&["log", "-r", "2", &fx.url], &fx.root);
    assert!(log.contains("修复：提交说明含中文\n第二行 & \"引号\""), "{log}");
    let changed = svn(&["log", "-v", "-q", "-r", "2", &fx.url], &fx.root);
    assert!(changed.contains("/a.txt") && changed.contains("/中文.txt") && !changed.contains("/b.txt"));
}

#[tokio::test]
async fn commit_rejects_empty_input_and_nothing_to_commit() {
    if !tools_available() {
        return;
    }
    let fx = Fixture::new();
    let wc = fx.seeded("wc", &[("a.txt", "a\n")]);
    assert!(ops::commit(&wc, &[], "msg", &none(), |_| {}).await.is_err());
    assert!(ops::commit(&wc, &s(&["a.txt"]), "  ", &none(), |_| {}).await.is_err());
    assert!(ops::commit(&wc, &s(&["a.txt"]), "nothing changed", &none(), |_| {}).await.is_err());
    assert!(ops::commit(&wc, &s(&["../x"]), "msg", &none(), |_| {}).await.is_err());
}

#[tokio::test]
async fn revert_add_and_cleanup() {
    if !tools_available() {
        return;
    }
    let fx = Fixture::new();
    let wc = fx.seeded("wc", &[("a.txt", "a\n")]);
    let wc_path = Path::new(&wc);

    std::fs::write(wc_path.join("a.txt"), "changed\n").unwrap();
    ops::revert(&wc, &s(&["a.txt"])).await.unwrap();
    assert_eq!(std::fs::read_to_string(wc_path.join("a.txt")).unwrap(), "a\n");
    assert!(ops::status(&wc).await.unwrap().is_empty());

    std::fs::create_dir_all(wc_path.join("新目录/子")).unwrap();
    std::fs::write(wc_path.join("新目录/子/n.txt"), "n\n").unwrap();
    ops::add(&wc, &s(&["新目录/子/n.txt"])).await.unwrap();
    let codes: Vec<_> = ops::status(&wc)
        .await
        .unwrap()
        .into_iter()
        .map(|e| (e.path, e.status_code))
        .collect();
    assert!(codes.contains(&("新目录".to_string(), "added".to_string())), "{codes:?}");
    assert!(codes.contains(&("新目录/子/n.txt".to_string(), "added".to_string())), "{codes:?}");
    ops::revert(&wc, &s(&["新目录"])).await.unwrap();
    assert_eq!(ops::status(&wc).await.unwrap().len(), 1); // 新目录 is unversioned again

    ops::cleanup(&wc).await.unwrap();
    assert!(ops::add(&wc, &[]).await.is_err());
}

#[tokio::test]
async fn delete_unversioned_refuses_tracked_files_and_removes_untracked() {
    if !tools_available() {
        return;
    }
    let fx = Fixture::new();
    let wc = fx.seeded("wc", &[("tracked.txt", "t\n")]);
    let wc_path = Path::new(&wc);
    std::fs::write(wc_path.join("junk.txt"), "j\n").unwrap();

    let removed = std::sync::Mutex::new(Vec::<PathBuf>::new());
    let remove = |p: &Path| -> Result<(), String> {
        removed.lock().unwrap().push(p.to_path_buf());
        std::fs::remove_file(p).map_err(|e| e.to_string())
    };

    // Tracked file in the list: nothing is removed, even the untracked one.
    let err = ops::delete_unversioned_with(&wc, &s(&["junk.txt", "tracked.txt"]), &remove).await;
    assert!(err.is_err());
    assert!(removed.lock().unwrap().is_empty());
    assert!(ops::delete_unversioned_with(&wc, &s(&["missing.txt"]), &remove).await.is_err());
    assert!(ops::delete_unversioned_with(&wc, &s(&["../escape"]), &remove).await.is_err());

    ops::delete_unversioned_with(&wc, &s(&["junk.txt"]), &remove).await.unwrap();
    assert!(!wc_path.join("junk.txt").exists());
    assert!(wc_path.join("tracked.txt").exists());
    assert_eq!(removed.lock().unwrap().len(), 1);
}

#[tokio::test]
async fn diff_text_binary_large_and_chinese_name() {
    if !tools_available() {
        return;
    }
    let fx = Fixture::new();
    let wc = fx.seeded("wc", &[("文档.txt", "一\n二\n三\n")]);
    let wc_path = Path::new(&wc);
    std::fs::write(wc_path.join("文档.txt"), "一\n贰\n三\n四\n").unwrap();

    let d = ops::diff(&wc, "文档.txt", None, false).await.unwrap();
    assert_eq!((d.path.as_str(), d.added, d.removed), ("文档.txt", 2, 1));
    assert!(!d.binary && d.too_large.is_none());
    assert_eq!(d.hunks[0].lines.iter().find(|l| l.kind == "del").unwrap().text, "二");

    // Binary file.
    std::fs::write(wc_path.join("img.bin"), [0u8, 1, 2, 3, 0, 255]).unwrap();
    svn(&["add", "img.bin"], wc_path);
    svn(&["propset", "svn:mime-type", "application/octet-stream", "img.bin"], wc_path);
    let b = ops::diff(&wc, "img.bin", None, false).await.unwrap();
    assert!(b.binary && b.hunks.is_empty());
    assert_eq!((b.size, b.base_size), (Some(6), None));

    // Too large unless forced.
    let big = "x\n".repeat(1_100_000);
    std::fs::write(wc_path.join("big.txt"), &big).unwrap();
    svn(&["add", "big.txt"], wc_path);
    let l = ops::diff(&wc, "big.txt", None, false).await.unwrap();
    assert_eq!(l.too_large, Some(big.len() as u64));
    assert!(l.hunks.is_empty());
    let forced = ops::diff(&wc, "big.txt", None, true).await.unwrap();
    assert!(forced.too_large.is_none());
    assert_eq!(forced.added, 1_100_000);

    // Stats over the whole working copy.
    let stats = ops::diff_stats(&wc).await.unwrap();
    let find = |p: &str| stats.iter().find(|s| s.path == p).unwrap_or_else(|| panic!("{p}: {stats:?}"));
    assert_eq!((find("文档.txt").added, find("文档.txt").removed), (2, 1));
    assert_eq!(find("big.txt").added, 1_100_000);

    // A committed revision.
    svn(&["commit", "-m", "m", "文档.txt"], wc_path);
    let r = ops::diff(&wc, "文档.txt", Some(2), false).await.unwrap();
    assert_eq!((r.added, r.removed), (2, 1));
}

#[tokio::test]
async fn binary_sizes_before_and_after_a_revision() {
    if !tools_available() {
        return;
    }
    let fx = Fixture::new();
    let wc = fx.checkout("wc");
    let wc_path = Path::new(&wc);
    std::fs::create_dir(wc_path.join("img")).unwrap();
    std::fs::write(wc_path.join("img/logo 1.bin"), [0u8, 1, 2, 3, 0, 255]).unwrap();
    svn(&["add", "img"], wc_path);
    svn(&["propset", "svn:mime-type", "application/octet-stream", "img/logo 1.bin"], wc_path);
    svn(&["commit", "-m", "add the logo"], wc_path);
    std::fs::write(wc_path.join("img/logo 1.bin"), [0u8; 40]).unwrap();
    svn(&["commit", "-m", "bigger logo"], wc_path);
    std::fs::remove_file(wc_path.join("img/logo 1.bin")).unwrap();
    svn(&["delete", "img/logo 1.bin"], wc_path);
    svn(&["commit", "-m", "drop the logo"], wc_path);

    let file = "img/logo 1.bin";
    assert_eq!(ops::binary_sizes_at(&wc, file, 1, None, &none()).await, (Some(6), None));
    assert_eq!(ops::binary_sizes_at(&wc, file, 2, None, &none()).await, (Some(40), Some(6)));
    assert_eq!(ops::binary_sizes_at(&wc, file, 3, None, &none()).await, (None, Some(40)));
    // A repository path (outside the working copy root form), and a branch / tag URL.
    assert_eq!(ops::binary_sizes_at(&wc, "/img/logo 1.bin", 2, None, &none()).await, (Some(40), Some(6)));
    assert_eq!(ops::binary_sizes_at(&wc, file, 2, Some(&fx.url), &none()).await, (Some(40), Some(6)));
}

#[tokio::test]
async fn workspaces_persist_and_describe() {
    if !tools_available() {
        return;
    }
    let fx = Fixture::new();
    svn(&["mkdir", "--parents", &format!("{}/branches/b1", fx.url), "-m", "layout"], &fx.root);
    let wc = fx.root.join("工作副本");
    svn(&["checkout", &format!("{}/branches/b1", fx.url), wc.to_str().unwrap()], &fx.root);
    let wc = wc.to_str().unwrap().to_string();
    let plain = std::env::temp_dir().join(format!("opensvn-not-wc-{}", std::process::id()));
    std::fs::create_dir_all(&plain).unwrap();
    let config = tempfile::tempdir().unwrap();

    assert!(store::add_workspace(config.path(), plain.to_str().unwrap()).await.is_err());
    let added = store::add_workspace(config.path(), &format!("{wc}/")).await.unwrap();
    assert_eq!(added.name, "工作副本");
    assert_eq!(added.path, wc);
    // Adding twice keeps one entry.
    store::add_workspace(config.path(), &wc).await.unwrap();
    assert_eq!(store::workspaces(config.path()).len(), 1);

    // A second entry that has since disappeared reports its own error.
    let gone = fx.root.join("gone");
    svn(&["checkout", &fx.url, gone.to_str().unwrap()], &fx.root);
    store::add_workspace(config.path(), gone.to_str().unwrap()).await.unwrap();
    std::fs::remove_dir_all(&gone).unwrap();

    let list = store::list_workspaces(config.path()).await;
    assert_eq!(list.len(), 2);
    assert_eq!(list[0].branch.as_deref(), Some("branches/b1"));
    assert_eq!(list[0].revision, Some(1));
    assert!(list[0].url.as_deref().unwrap().ends_with("/branches/b1"));
    assert!(list[0].error.is_none());
    assert!(list[1].error.is_some());
    assert!(list[1].url.is_none());

    store::remove_workspace(config.path(), &wc).unwrap();
    assert_eq!(store::workspaces(config.path()).len(), 1);
    assert!(Path::new(&wc).exists()); // disk untouched
    let _ = std::fs::remove_dir_all(&plain);
}

#[tokio::test]
async fn errors_are_classified() {
    if !tools_available() {
        return;
    }
    use super::error::{CommandError, ErrorKind};
    let plain = std::env::temp_dir().join(format!("opensvn-plain-{}", std::process::id()));
    std::fs::create_dir_all(&plain).unwrap();
    let err = ops::info(plain.to_str().unwrap()).await.unwrap_err();
    let err = CommandError::from(err);
    assert_eq!(err.kind, ErrorKind::NotWorkingCopy, "{err:?}");
    assert_eq!(err.code.as_deref(), Some("E155007"));
    assert!(err.message.contains("svn: E155007"));
    let _ = std::fs::remove_dir_all(&plain);
}

// ---- batch 2 ------------------------------------------------------------------

fn as_user(user: &str) -> NetSession {
    NetSession::from_credentials(Some(&Credentials {
        username: user.into(),
        password: String::new(),
        remember: true,
    }))
}

/// Commit `content` to `file` in `wc` as `user` (the file:// repo trusts any name).
fn commit_as(wc: &str, user: &str, file: &str, content: &str, message: &str) {
    let wc_path = Path::new(wc);
    let existed = wc_path.join(file).exists();
    std::fs::write(wc_path.join(file), content).unwrap();
    if !existed {
        svn(&["add", file], wc_path);
    }
    svn(&["commit", "--username", user, "-m", message], wc_path);
}

fn query(limit: u32) -> ops::LogQuery {
    ops::LogQuery { limit, ..Default::default() }
}

#[tokio::test]
async fn log_pages_search_and_filters() {
    if !tools_available() {
        return;
    }
    let fx = Fixture::new();
    let wc = fx.checkout("wc");
    commit_as(&wc, "alice", "a.txt", "1\n", "第一版：初始化");
    commit_as(&wc, "bob", "a.txt", "2\n", "第二版：修复登录");
    commit_as(&wc, "alice", "b.txt", "b\n", "第三版：新增 b");
    commit_as(&wc, "bob", "a.txt", "4\n", "第四版：登录再修");
    commit_as(&wc, "alice", "a.txt", "5\n", "第五版：收尾");

    let revs = |entries: &[super::types::SvnLogEntry]| entries.iter().map(|e| e.revision).collect::<Vec<_>>();
    let page1 = ops::log(&wc, &query(2), &none()).await.unwrap();
    assert_eq!(revs(&page1), [5, 4]);
    assert_eq!(page1[0].message, "第五版：收尾");
    assert_eq!(page1[0].author, "alice");
    assert!(page1[0].changed_paths.iter().any(|p| p.path == "/a.txt" && p.action == "M" && p.kind == "file"));
    let page2 = ops::log(&wc, &ops::LogQuery { before: Some(4), ..query(2) }, &none()).await.unwrap();
    assert_eq!(revs(&page2), [3, 2]);
    let page3 = ops::log(&wc, &ops::LogQuery { before: Some(2), ..query(2) }, &none()).await.unwrap();
    assert_eq!(revs(&page3), [1]);
    assert!(ops::log(&wc, &ops::LogQuery { before: Some(1), ..query(2) }, &none()).await.unwrap().is_empty());

    // svn --search matches the message text.
    let found = ops::log(&wc, &ops::LogQuery { search: Some("登录".into()), ..query(10) }, &none())
        .await
        .unwrap();
    assert_eq!(revs(&found), [4, 2]);

    // Author filter keeps filling the page across batches.
    let alice = ops::log(&wc, &ops::LogQuery { author: Some("ALICE".into()), ..query(2) }, &none())
        .await
        .unwrap();
    assert_eq!(revs(&alice), [5, 3]);
    let alice2 = ops::log(
        &wc,
        &ops::LogQuery { author: Some("alice".into()), before: Some(3), ..query(2) },
        &none(),
    )
    .await
    .unwrap();
    assert_eq!(revs(&alice2), [1]);

    // A target limits the history to one file.
    let only_b = ops::log(&wc, &ops::LogQuery { target: Some("b.txt".into()), ..query(10) }, &none())
        .await
        .unwrap();
    assert_eq!(revs(&only_b), [3]);

    // Everything is from today: a 1-day window keeps all, 0 days drops all.
    let recent = ops::log(&wc, &ops::LogQuery { since_days: Some(1), ..query(10) }, &none())
        .await
        .unwrap();
    assert_eq!(recent.len(), 5);
    let none_left = ops::log(&wc, &ops::LogQuery { since_days: Some(0), ..query(10) }, &none())
        .await
        .unwrap();
    assert!(none_left.is_empty());
}

#[tokio::test]
async fn log_date_range_and_copyfrom() {
    if !tools_available() {
        return;
    }
    let fx = Fixture::new();
    let wc = fx.checkout("wc");
    commit_as(&wc, "alice", "a.txt", "1\n", "r1");
    commit_as(&wc, "bob", "a.txt", "2\n", "r2");
    commit_as(&wc, "alice", "a.txt", "3\n", "r3");
    commit_as(&wc, "bob", "a.txt", "4\n", "r4");
    // Back-date the revisions (noon UTC keeps the same calendar day in any time zone).
    let repo = fx.root.join("repo");
    for (rev, date) in [
        (1, "2026-03-10T12:00:00.000000Z"),
        (2, "2026-03-11T12:00:00.000000Z"),
        (3, "2026-03-11T13:00:00.000000Z"),
        (4, "2026-03-13T12:00:00.000000Z"),
    ] {
        let value = fx.root.join(format!("date{rev}"));
        std::fs::write(&value, date).unwrap();
        let out = Command::new("svnadmin")
            .args(["setrevprop", repo.to_str().unwrap(), "-r", &rev.to_string(), "svn:date", value.to_str().unwrap()])
            .output()
            .unwrap();
        assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
    }
    let revs = |entries: &[super::types::SvnLogEntry]| entries.iter().map(|e| e.revision).collect::<Vec<_>>();
    let range = |start: Option<&str>, end: Option<&str>, before: Option<u64>, limit: u32| ops::LogQuery {
        start_date: start.map(Into::into),
        end_date: end.map(Into::into),
        before,
        ..query(limit)
    };
    let run = |q: ops::LogQuery| {
        let wc = wc.clone();
        async move { ops::log(&wc, &q, &none()).await.unwrap() }
    };
    assert_eq!(revs(&run(range(Some("2026-03-11"), Some("2026-03-12"), None, 10)).await), [3, 2]);
    assert_eq!(revs(&run(range(Some("2026-03-11"), None, None, 10)).await), [4, 3, 2]);
    assert_eq!(revs(&run(range(None, Some("2026-03-11"), None, 10)).await), [3, 2, 1]);
    assert_eq!(revs(&run(range(Some("2026-03-12"), None, None, 10)).await), [4]);
    assert_eq!(revs(&run(range(Some("2026-03-10"), Some("2026-03-10"), None, 10)).await), [1]);
    assert!(run(range(None, Some("2026-03-09"), None, 10)).await.is_empty());
    assert!(run(range(Some("2026-03-14"), None, None, 10)).await.is_empty());
    // Paging inside a range, and an author filter inside a range.
    assert_eq!(revs(&run(range(Some("2026-03-10"), None, None, 2)).await), [4, 3]);
    assert_eq!(revs(&run(range(Some("2026-03-10"), None, Some(3), 2)).await), [2, 1]);
    assert_eq!(revs(&run(range(Some("2026-03-10"), Some("2026-03-11"), Some(3), 2)).await), [2, 1]);
    let alice = ops::LogQuery { author: Some("alice".into()), ..range(Some("2026-03-11"), None, None, 10) };
    assert_eq!(revs(&run(alice).await), [3]);
    // Not a date: refused before svn is asked.
    let bad = ops::log(&wc, &range(Some("2026-3-1"), None, None, 10), &none()).await;
    assert!(bad.is_err());
    let bad = ops::log(&wc, &range(None, Some("x'}"), None, 10), &none()).await;
    assert!(bad.is_err());

    // A copy shows where it came from.
    std::fs::create_dir(Path::new(&wc).join("trunk")).unwrap();
    svn(&["add", "trunk"], Path::new(&wc));
    svn(&["commit", "-m", "make trunk dir"], Path::new(&wc));
    svn(&["copy", "trunk", "tag1"], Path::new(&wc));
    svn(&["commit", "-m", "make the tag"], Path::new(&wc));
    let top = &run(query(1)).await[0];
    let copied = top.changed_paths.iter().find(|p| p.path == "/tag1").unwrap();
    assert_eq!(copied.copyfrom_path.as_deref(), Some("/trunk"));
    assert_eq!(copied.copyfrom_rev, Some(top.revision - 1));
    let plain = &run(ops::LogQuery { before: Some(top.revision), ..query(1) }).await[0];
    assert!(plain.changed_paths.iter().all(|p| p.copyfrom_path.is_none()));
}

#[test]
fn svn_dates_and_relative_paths() {
    assert_eq!(ops::parse_svn_date("1970-01-02T00:00:01.000000Z"), Some(86401));
    assert_eq!(ops::parse_svn_date("2026-12-15T14:37:09.107618Z"), Some(1_797_345_429));
    assert_eq!(ops::parse_svn_date("garbage"), None);
    assert_eq!(ops::relative_to_wc("/trunk/proj/a.txt", "/trunk/proj"), "a.txt");
    assert_eq!(ops::relative_to_wc("/trunk/proj", "/trunk/proj"), ".");
    assert_eq!(ops::relative_to_wc("/trunk/projx/a.txt", "/trunk/proj"), "/trunk/projx/a.txt");
    assert_eq!(ops::relative_to_wc("/other/a.txt", "/trunk/proj"), "/other/a.txt");
    assert_eq!(ops::relative_to_wc("/a.txt", ""), "a.txt");
    assert_eq!(ops::split_lines("a\r\nb\n"), ["a", "b"]);
    assert_eq!(ops::split_lines("a\n\nb"), ["a", "", "b"]);
    assert!(ops::split_lines("").is_empty());
}

#[tokio::test]
async fn incoming_log_and_revision_files() {
    if !tools_available() {
        return;
    }
    let fx = Fixture::new();
    svn(&["mkdir", "--parents", &format!("{}/trunk/proj", fx.url), "-m", "layout"], &fx.root);
    let a = fx.root.join("a");
    svn(&["checkout", &format!("{}/trunk/proj", fx.url), a.to_str().unwrap()], &fx.root);
    let a = a.to_str().unwrap().to_string();
    commit_as(&a, "alice", "one.txt", "1\n", "加 one");
    svn(&["update"], Path::new(&a));
    assert!(ops::incoming_log(&a, None, &none()).await.unwrap().is_empty());

    // Another working copy commits twice; one change is outside `proj`.
    let b = fx.root.join("b");
    svn(&["checkout", &format!("{}/trunk/proj", fx.url), b.to_str().unwrap()], &fx.root);
    let b = b.to_str().unwrap().to_string();
    std::fs::create_dir(Path::new(&b).join("子目录")).unwrap();
    std::fs::write(Path::new(&b).join("子目录/中文.txt"), "x\n").unwrap();
    svn(&["add", "子目录"], Path::new(&b));
    std::fs::write(Path::new(&b).join("one.txt"), "changed\n").unwrap();
    svn(&["commit", "--username", "bob", "-m", "子目录和改 one"], Path::new(&b));
    svn(&["mkdir", &format!("{}/branches", fx.url), "-m", "outside"], &fx.root);

    let incoming = ops::incoming_log(&a, None, &none()).await.unwrap();
    // Revision 4 only touched /branches, which is not part of this working copy.
    assert_eq!(incoming.iter().map(|e| e.revision).collect::<Vec<_>>(), [3]);
    assert_eq!(incoming[0].author, "bob");

    let files = ops::revision_files(&a, 3, &none()).await.unwrap();
    let find = |p: &str| files.iter().find(|f| f.path == p).unwrap_or_else(|| panic!("{p}: {files:?}"));
    assert_eq!((find("one.txt").action.as_str(), find("one.txt").kind.as_str()), ("M", "file"));
    assert_eq!((find("子目录").action.as_str(), find("子目录").kind.as_str()), ("A", "dir"));
    assert_eq!(find("子目录/中文.txt").action, "A");
    // Revision 4 only touched /branches, outside this working copy.
    let outside = ops::revision_files(&a, 4, &none()).await.unwrap();
    assert_eq!(outside.len(), 1);
    assert_eq!(outside[0].path, "/branches");
}

#[tokio::test]
async fn blame_aligns_authors_text_crlf_and_binary() {
    if !tools_available() {
        return;
    }
    use super::error::{CommandError, ErrorKind};
    let fx = Fixture::new();
    let wc = fx.checkout("wc");
    commit_as(&wc, "alice", "文档.txt", "第一行\n第二行\n第三行\n", "alice 写三行");
    commit_as(&wc, "bob", "文档.txt", "第一行\n第二行（bob 改）\n第三行\n第四行\n", "bob 改第二行并加第四行");
    svn(&["update"], Path::new(&wc));

    let lines = ops::blame(&wc, "文档.txt", None, &none()).await.unwrap();
    assert_eq!(lines.len(), 4);
    let row = |i: usize| (lines[i].line, lines[i].revision, lines[i].author.as_deref(), lines[i].text.as_str());
    assert_eq!(row(0), (1, Some(1), Some("alice"), "第一行"));
    assert_eq!(row(1), (2, Some(2), Some("bob"), "第二行（bob 改）"));
    assert_eq!(row(2), (3, Some(1), Some("alice"), "第三行"));
    assert_eq!(row(3), (4, Some(2), Some("bob"), "第四行"));
    assert!(lines[0].date.as_deref().unwrap().ends_with('Z'));

    // At an older revision.
    let old = ops::blame(&wc, "文档.txt", Some(1), &none()).await.unwrap();
    assert_eq!(old.len(), 3);
    assert_eq!(old[1].text, "第二行");
    assert_eq!(old[1].author.as_deref(), Some("alice"));

    // A local, uncommitted line has no revision or author; text is the working file.
    std::fs::write(Path::new(&wc).join("文档.txt"), "第一行\n本地新增\n第二行（bob 改）\n第三行\n第四行\n").unwrap();
    let local = ops::blame(&wc, "文档.txt", None, &none()).await.unwrap();
    assert_eq!(local.len(), 5);
    assert_eq!((local[1].revision, local[1].author.as_deref(), local[1].text.as_str()), (None, None, "本地新增"));
    assert_eq!(local[2].author.as_deref(), Some("bob"));

    // CRLF file: no stray \r in the text.
    commit_as(&wc, "alice", "win.txt", "one\r\ntwo\r\n", "crlf");
    let crlf = ops::blame(&wc, "win.txt", Some(3), &none()).await.unwrap();
    assert_eq!(crlf.iter().map(|l| l.text.as_str()).collect::<Vec<_>>(), ["one", "two"]);

    // Binary content is refused with its own kind.
    std::fs::write(Path::new(&wc).join("img.bin"), [0u8, 1, 2, 3, 255]).unwrap();
    svn(&["add", "img.bin"], Path::new(&wc));
    svn(&["commit", "--username", "alice", "-m", "bin"], Path::new(&wc));
    let err = ops::blame(&wc, "img.bin", None, &none()).await.unwrap_err();
    assert_eq!(CommandError::from(err).kind, ErrorKind::Binary);
    let err = ops::blame(&wc, "img.bin", Some(4), &none()).await.unwrap_err();
    assert_eq!(CommandError::from(err).kind, ErrorKind::Binary);
    assert!(ops::blame(&wc, "../x", None, &none()).await.is_err());

    // Lines without an author (e.g. imported) read as None, not as an empty name.
    let anonymous = ops::blame(&wc, "文档.txt", Some(2), &as_user("")).await.unwrap();
    assert!(anonymous.iter().all(|l| l.author.is_some()));
}

#[tokio::test]
async fn checkout_progress_revision_workspace_and_dest_check() {
    if !tools_available() {
        return;
    }
    use super::error::{CommandError, ErrorKind};
    let fx = Fixture::new();
    let seed = fx.seeded("seed", &[("a.txt", "a\n"), ("b.txt", "b\n"), ("中文.txt", "c\n")]);
    commit_as(&seed, "alice", "late.txt", "later\n", "r2");

    // Non-empty destination (and a file as destination) is refused before svn runs.
    let busy = fx.root.join("busy");
    std::fs::create_dir_all(&busy).unwrap();
    std::fs::write(busy.join("keep.txt"), "x").unwrap();
    for dest in [busy.to_str().unwrap().to_string(), busy.join("keep.txt").to_str().unwrap().to_string()] {
        let err = ops::checkout(&fx.url, &dest, None, &none(), None, |_, _| {}).await.unwrap_err();
        assert_eq!(CommandError::from(err).kind, ErrorKind::DestNotEmpty);
    }
    assert!(busy.join("keep.txt").exists());

    // Existing empty directory works; progress counts the A lines.
    let dest = fx.root.join("fresh");
    std::fs::create_dir_all(&dest).unwrap();
    let mut events: Vec<(String, u32)> = Vec::new();
    let result = ops::checkout(&fx.url, dest.to_str().unwrap(), None, &none(), None, |line, n| {
        events.push((line.to_string(), n))
    })
    .await
    .unwrap();
    assert_eq!(result.revision, 2);
    assert_eq!(events.iter().filter(|(l, _)| l.starts_with("A ")).count(), 4);
    assert_eq!(events.iter().map(|(_, n)| *n).max(), Some(4));
    let counts: Vec<u32> = events.iter().filter(|(l, _)| l.starts_with("A ")).map(|(_, n)| *n).collect();
    assert_eq!(counts, [1, 2, 3, 4]);
    assert!(dest.join("中文.txt").is_file());

    // A pinned revision, into a path that does not exist yet.
    let old = fx.root.join("old/wc");
    let result = ops::checkout(&fx.url, old.to_str().unwrap(), Some(1), &none(), None, |_, _| {})
        .await
        .unwrap();
    assert_eq!(result.revision, 1);
    assert!(!old.join("late.txt").exists());

    // The caller adds it to the workspace list afterwards.
    let config = tempfile::tempdir().unwrap();
    let added = store::add_workspace(config.path(), old.to_str().unwrap()).await.unwrap();
    assert_eq!(added.path, old.to_str().unwrap());
}

#[tokio::test]
async fn cancel_stops_checkout_and_cleans_destination() {
    if !tools_available() {
        return;
    }
    use super::error::{CommandError, ErrorKind};
    use super::executor::{cancel_op, register_cancel};
    let fx = Fixture::new();
    let seed = fx.seeded("seed", &[("a.txt", "a\n")]);
    let _ = seed;
    let dest = fx.root.join("will-cancel");
    let handle = register_cancel("test-cancel-checkout");
    assert_eq!(cancel_op("other-op"), 0);
    assert_eq!(cancel_op("test-cancel-checkout"), 1);
    let err = ops::checkout(&fx.url, dest.to_str().unwrap(), None, &none(), Some(&handle), |_, _| {})
        .await
        .unwrap_err();
    assert_eq!(CommandError::from(err).kind, ErrorKind::Cancelled);
    assert!(!dest.exists());
    drop(handle);
    assert_eq!(cancel_op("test-cancel-checkout"), 0);

    // A destination that already existed (empty) stays, emptied; one with files is never touched.
    let empty = fx.root.join("was-empty");
    std::fs::create_dir(&empty).unwrap();
    let handle = register_cancel("test-cancel-checkout-2");
    assert_eq!(cancel_op("test-cancel-checkout-2"), 1);
    let err = ops::checkout(&fx.url, empty.to_str().unwrap(), None, &none(), Some(&handle), |_, _| {})
        .await
        .unwrap_err();
    assert_eq!(CommandError::from(err).kind, ErrorKind::Cancelled);
    assert!(empty.is_dir() && std::fs::read_dir(&empty).unwrap().next().is_none());
    let busy = fx.root.join("has-files");
    std::fs::create_dir(&busy).unwrap();
    std::fs::write(busy.join("mine.txt"), "keep").unwrap();
    let err = ops::checkout(&fx.url, busy.to_str().unwrap(), None, &none(), None, |_, _| {})
        .await
        .unwrap_err();
    assert_eq!(CommandError::from(err).kind, ErrorKind::DestNotEmpty);
    assert_eq!(std::fs::read_to_string(busy.join("mine.txt")).unwrap(), "keep");
}

#[tokio::test]
async fn credentials_reach_svn_as_the_commit_author_and_through_stdin() {
    if !tools_available() {
        return;
    }
    let fx = Fixture::new();
    let wc = fx.seeded("wc", &[("a.txt", "a\n")]);
    std::fs::write(Path::new(&wc).join("a.txt"), "b\n").unwrap();
    // A password goes through --password-from-stdin; file:// ignores it but must not choke.
    let net = NetSession::from_credentials(Some(&Credentials {
        username: "carol".into(),
        password: "s3cret".into(),
        remember: false,
    }));
    assert_eq!(net.stdin.as_deref(), Some("s3cret"));
    let result = ops::commit(&wc, &s(&["a.txt"]), "带凭据的提交", &net, |_| {}).await.unwrap();
    assert_eq!(result.revision, 2);
    let log = ops::log(&wc, &query(1), &net).await.unwrap();
    assert_eq!(log[0].author, "carol");
    // update streams through the same session (stdin piped).
    let up = ops::update(&wc, None, &net, None, |_| {}).await.unwrap();
    assert_eq!(up.revision, 2);
}

#[tokio::test]
async fn add_clears_false_binary_mark_and_diff_shows_chinese_text() {
    if !tools_available() {
        return;
    }
    let fx = Fixture::new();
    let wc = fx.checkout("wc");
    let wc_path = Path::new(&wc);
    let mut text = String::new();
    for _ in 0..30 {
        text.push_str("这是一段很长的中文说明文字，用来测试版本控制系统是否会误判为二进制文件。\n");
    }
    text.push_str("class A {}\n");
    // Control: native `svn add` must mis-mark this content, proving the data triggers it.
    std::fs::write(wc_path.join("control.md"), &text).unwrap();
    svn(&["add", "control.md"], wc_path);
    let control = svn(&["propget", "svn:mime-type", "control.md"], wc_path);
    assert_eq!(control.trim(), "application/octet-stream");
    std::fs::write(wc_path.join("说明.java"), &text).unwrap();
    std::fs::write(wc_path.join("笔记.md"), &text).unwrap();
    std::fs::write(wc_path.join("data.bin"), [0u8, 1, 2, 3, 0, 255, 0, 9]).unwrap();
    ops::add(&wc, &s(&["说明.java", "笔记.md", "data.bin"])).await.unwrap();

    for f in ["说明.java", "笔记.md"] {
        let props = svn(&["proplist", f], wc_path);
        assert!(!props.contains("svn:mime-type"), "{f}: {props}");
    }
    let bin = svn(&["propget", "svn:mime-type", "data.bin"], wc_path);
    assert_eq!(bin.trim(), "application/octet-stream");

    svn(&["commit", "-m", "seed"], wc_path);
    std::fs::write(wc_path.join("说明.java"), text.replace("class A {}", "class B {}")).unwrap();
    std::fs::write(wc_path.join("data.bin"), [0u8, 7, 7, 0, 1]).unwrap();

    let d = ops::diff(&wc, "说明.java", None, false).await.unwrap();
    assert!(!d.binary && !d.hunks.is_empty());
    assert_eq!((d.added, d.removed), (1, 1));
    let b = ops::diff(&wc, "data.bin", None, false).await.unwrap();
    assert!(b.binary && b.hunks.is_empty());

    // A file wrongly marked as binary is still diffed as text (--force).
    svn(&["propset", "svn:mime-type", "application/octet-stream", "笔记.md"], wc_path);
    std::fs::write(wc_path.join("笔记.md"), text.replace("class A {}", "class C {}")).unwrap();
    let m = ops::diff(&wc, "笔记.md", None, false).await.unwrap();
    assert!(!m.binary && m.added == 1);

    let stats = ops::diff_stats(&wc).await.unwrap();
    let bin_stat = stats.iter().find(|x| x.path == "data.bin").unwrap();
    assert_eq!((bin_stat.added, bin_stat.removed), (0, 0));
    let java = stats.iter().find(|x| x.path == "说明.java").unwrap();
    assert_eq!((java.added, java.removed), (1, 1));
}

#[tokio::test]
async fn conflict_helper_files_are_not_untracked() {
    if !tools_available() {
        return;
    }
    let fx = Fixture::new();
    let a = fx.seeded("a", &[("f.txt", "one\n"), ("keep.txt", "k\n")]);
    let b = fx.checkout("b");
    std::fs::write(Path::new(&a).join("f.txt"), "from A\n").unwrap();
    svn(&["commit", "-m", "A edits"], Path::new(&a));
    std::fs::write(Path::new(&b).join("f.txt"), "from B local\n").unwrap();
    std::fs::write(Path::new(&b).join("real-new.txt"), "n\n").unwrap();
    svn(&["update", "--accept", "postpone"], Path::new(&b));

    let entries = ops::status(&b).await.unwrap();
    let paths: Vec<_> = entries.iter().map(|e| (e.path.as_str(), e.status_code.as_str())).collect();
    assert_eq!(paths, [("f.txt", "conflicted"), ("real-new.txt", "unversioned")], "{paths:?}");
    let mut files = entries[0].conflict_files.clone();
    files.sort();
    assert_eq!(files, ["f.txt.mine", "f.txt.r1", "f.txt.r2"]);
    assert!(entries[1].conflict_files.is_empty());
}

#[tokio::test]
async fn incoming_ignores_revisions_already_in_a_mixed_revision_working_copy() {
    if !tools_available() {
        return;
    }
    let fx = Fixture::new();
    let a = fx.seeded("a", &[("mine.txt", "0\n"), ("shared.txt", "0\n")]);
    // Three local commits without updating the root: BASE of root stays behind.
    for n in 1..=3 {
        std::fs::write(Path::new(&a).join("mine.txt"), format!("{n}\n")).unwrap();
        svn(&["commit", "-m", &format!("local {n}")], Path::new(&a));
    }
    // Someone else commits twice to another file.
    let b = fx.checkout("b");
    std::fs::write(Path::new(&b).join("shared.txt"), "b1\n").unwrap();
    svn(&["commit", "--username", "bob", "-m", "b1"], Path::new(&b));
    std::fs::write(Path::new(&b).join("shared.txt"), "b2\n").unwrap();
    svn(&["commit", "--username", "bob", "-m", "b2"], Path::new(&b));

    let count = ops::incoming_count(&a, &none()).await.unwrap();
    assert_eq!(count.count, 2, "{count:?}");
    let log = ops::incoming_log(&a, None, &none()).await.unwrap();
    assert_eq!(log.iter().map(|e| e.author.as_str()).collect::<Vec<_>>(), ["bob", "bob"]);
    assert_eq!(log.len(), 2);

    svn(&["update"], Path::new(&a));
    assert_eq!(ops::incoming_count(&a, &none()).await.unwrap().count, 0);
    assert!(ops::incoming_log(&a, None, &none()).await.unwrap().is_empty());
}

#[tokio::test]
async fn incoming_count_reports_files_not_directories() {
    if !tools_available() {
        return;
    }
    let fx = Fixture::new();
    let a = fx.seeded("a", &[("one.txt", "0\n"), ("two.txt", "0\n")]);
    let b = fx.checkout("b");
    // r2: edit two files; r3: add a new file and set a property on the root directory.
    std::fs::write(Path::new(&b).join("one.txt"), "1\n").unwrap();
    std::fs::write(Path::new(&b).join("two.txt"), "1\n").unwrap();
    svn(&["commit", "-m", "edit two"], Path::new(&b));
    svn(&["update"], Path::new(&b));
    std::fs::write(Path::new(&b).join("three.txt"), "new\n").unwrap();
    svn(&["add", "three.txt"], Path::new(&b));
    svn(&["propset", "svn:ignore", "*.log", "."], Path::new(&b));
    svn(&["commit", "-m", "add and dir prop"], Path::new(&b));

    let count = ops::incoming_count(&a, &none()).await.unwrap();
    assert_eq!((count.count, count.files), (2, 3), "{count:?}");
    svn(&["update"], Path::new(&a));
    let after = ops::incoming_count(&a, &none()).await.unwrap();
    assert_eq!((after.count, after.files), (0, 0));
}

#[tokio::test]
async fn status_tells_a_property_only_change_from_a_content_change() {
    if !tools_available() {
        return;
    }
    let fx = Fixture::new();
    let wc = fx.seeded("wc", &[("a.txt", "a\n"), ("b.txt", "b\n")]);
    let wc_path = Path::new(&wc);
    svn(&["propset", "svn:eol-style", "native", "a.txt"], wc_path);
    std::fs::write(wc_path.join("b.txt"), "b2\n").unwrap();
    let list = ops::status(&wc).await.unwrap();
    let of = |name: &str| list.iter().find(|s| s.path == name).unwrap_or_else(|| panic!("{name}: {list:?}"));
    // Only the properties changed: the item itself is normal, the property column says modified.
    assert_eq!((of("a.txt").status_code.as_str(), of("a.txt").prop_status.as_str()), ("normal", "modified"));
    assert_eq!((of("b.txt").status_code.as_str(), of("b.txt").prop_status.as_str()), ("modified", "none"));
}

#[test]
fn commit_tracker_follows_svn_output() {
    let mut t = ops::CommitTracker::new(4, |p: &str| p != "docs" && p != "old.txt");
    assert_eq!(t.feed("Sending        .", true).map(|p| (p.phase, p.done, p.total)), Some(("prepare", 1, 4)));
    assert_eq!(t.feed("Adding         docs", true).map(|p| p.line), Some("docs".to_string()));
    assert_eq!(t.feed("Adding  (bin)  docs/图.png", true).map(|p| p.line), Some("docs/图.png".to_string()));
    assert_eq!(t.feed("Deleting       old.txt", true).map(|p| p.done), Some(4));
    // "." is treated as a file by this test's is_file, so two dots are expected.
    assert_eq!(t.feed("Transmitting file data .", false).map(|p| (p.phase, p.done, p.total)), Some(("transmit", 1, 2)));
    assert_eq!(t.feed("Transmitting file data ..done", true).map(|p| (p.done, p.total)), Some((2, 2)));
    assert_eq!(t.feed("Committing transaction...", true).map(|p| p.phase), Some("finalize"));
    assert!(t.feed("Committed revision 9.", true).is_none());
    assert!(t.feed("Sending", false).is_none());
}

#[tokio::test]
async fn incoming_log_filters_by_target() {
    if !tools_available() {
        return;
    }
    let fx = Fixture::new();
    let a = fx.seeded("a", &[("a.txt", "0\n"), ("b.txt", "0\n")]);
    let b = fx.checkout("b");
    std::fs::write(Path::new(&b).join("a.txt"), "1\n").unwrap();
    svn(&["commit", "--username", "bob", "-m", "改 a"], Path::new(&b));
    std::fs::write(Path::new(&b).join("b.txt"), "1\n").unwrap();
    svn(&["commit", "--username", "bob", "-m", "改 b"], Path::new(&b));

    let all = ops::incoming_log(&a, None, &none()).await.unwrap();
    assert_eq!(all.len(), 2);
    let only_b = ops::incoming_log(&a, Some("b.txt"), &none()).await.unwrap();
    assert_eq!(only_b.len(), 1);
    assert_eq!(only_b[0].message.trim(), "改 b");
    assert_eq!(ops::incoming_log(&a, Some("."), &none()).await.unwrap().len(), 2);
    assert!(ops::incoming_log(&a, Some("../x"), &none()).await.is_err());
    assert!(ops::incoming_log(&a, Some("/etc"), &none()).await.is_err());
}

#[tokio::test]
async fn log_rejects_unsafe_target() {
    let query = ops::LogQuery { limit: 10, target: Some("../x".into()), ..Default::default() };
    assert!(ops::log("/nonexistent", &query, &none()).await.is_err());
    let query = ops::LogQuery { limit: 10, target: Some("/abs".into()), ..Default::default() };
    assert!(ops::log("/nonexistent", &query, &none()).await.is_err());
}

#[tokio::test]
async fn diff_reports_property_change_on_root() {
    if !tools_available() {
        return;
    }
    let fx = Fixture::new();
    let a = fx.seeded("a", &[("a.txt", "0\n")]);
    svn(&["propset", "svn:ignore", "build\n*.log", "."], Path::new(&a));
    let d = ops::diff(&a, ".", None, false).await.unwrap();
    assert!(d.hunks.is_empty());
    assert_eq!(d.props.len(), 1, "{d:?}");
    assert_eq!(d.props[0].name, "svn:ignore");
    assert_eq!(d.props[0].action, "added");
    assert_eq!(d.props[0].new.as_deref(), Some("build\n*.log"));
}

#[tokio::test]
async fn incoming_works_when_wc_url_has_chinese() {
    if !tools_available() {
        return;
    }
    let fx = Fixture::new();
    let seed = fx.checkout("seed");
    std::fs::create_dir_all(Path::new(&seed).join("结算中心")).unwrap();
    std::fs::write(Path::new(&seed).join("结算中心").join("a.txt"), "0\n").unwrap();
    svn(&["add", "结算中心"], Path::new(&seed));
    svn(&["commit", "-m", "init"], Path::new(&seed));
    // Two checkouts of the Chinese-named folder: its URL is percent-encoded.
    let sub_url = format!("{}/结算中心", fx.url);
    let a = fx.root.join("a");
    let b = fx.root.join("b");
    svn(&["checkout", &sub_url, a.to_str().unwrap()], &fx.root);
    svn(&["checkout", &sub_url, b.to_str().unwrap()], &fx.root);
    std::fs::write(b.join("a.txt"), "1\n").unwrap();
    svn(&["commit", "-m", "改 a"], &b);

    let a = a.to_str().unwrap();
    let count = ops::incoming_count(a, &none()).await.unwrap();
    assert_eq!(count.count, 1);
    let only_a = ops::incoming_log(a, Some("a.txt"), &none()).await.unwrap();
    assert_eq!(only_a.len(), 1);
}

// ---- conflicts -------------------------------------------------------------

use super::conflict as cf;

/// Two working copies of one repository. In `a` every file is committed with its
/// `theirs` content; in `b` (checked out before that) the file gets its `mine`
/// content, then `b` is updated with `--accept postpone`. Returns `(a, b)`.
/// `(name, base, theirs, mine)`.
type ConflictFile<'a> = (&'a str, &'a [u8], &'a [u8], &'a [u8]);

fn conflict_pair(fx: &Fixture, files: &[ConflictFile]) -> (String, String) {
    let a = fx.checkout("a");
    let a_path = Path::new(&a);
    for (name, base, _, _) in files {
        std::fs::write(a_path.join(name), base).unwrap();
        svn(&["add", name], a_path);
    }
    svn(&["commit", "-m", "base"], a_path);
    let b = fx.checkout("b");
    let b_path = Path::new(&b);
    for (name, _, theirs, mine) in files {
        std::fs::write(a_path.join(name), theirs).unwrap();
        std::fs::write(b_path.join(name), mine).unwrap();
    }
    svn(&["commit", "-m", "theirs"], a_path);
    svn(&["update", "--accept", "postpone"], b_path);
    (a, b)
}

fn choice(index: usize, choice: &str, text: Option<&str>) -> cf::ResolveChoice {
    cf::ResolveChoice { index, choice: choice.into(), text: text.map(String::from) }
}

const TWO_BLOCK_BASE: &[u8] = b"h1\nline2\nm1\nm2\nm3\nm4\nm5\nline8\nt1\n";
const TWO_BLOCK_THEIRS: &[u8] = b"h1\nTHEIRS2\nm1\nm2\nm3\nm4\nm5\nTHEIRS8\nt1\n";
const TWO_BLOCK_MINE: &[u8] = b"h1\nMINE2\nm1\nm2\nm3\nm4\nm5\nMINE8\nt1\n";

#[tokio::test]
async fn text_conflict_detail_and_block_resolution() {
    if !tools_available() {
        return;
    }
    let fx = Fixture::new();
    let (_a, b) = conflict_pair(&fx, &[("f.txt", TWO_BLOCK_BASE, TWO_BLOCK_THEIRS, TWO_BLOCK_MINE)]);

    let detail = cf::conflict_detail(&b, "f.txt").await.unwrap();
    assert_eq!((detail.kind.as_str(), detail.operation.as_str()), ("text", "update"));
    assert_eq!((detail.left_revision, detail.right_revision), (Some(1), Some(2)));
    assert!(detail.editable);
    assert_eq!(detail.line_ending, "lf");
    assert_eq!(detail.fingerprint.len(), 64);
    assert_eq!(detail.blocks.len(), 2);
    let (b0, b1) = (&detail.blocks[0], &detail.blocks[1]);
    assert_eq!((b0.index, b0.start_line, b0.end_line), (0, 2, 8));
    assert_eq!(b0.mine, ["MINE2"]);
    assert_eq!(b0.base.as_deref(), Some(&["line2".to_string()][..]));
    assert_eq!(b0.theirs, ["THEIRS2"]);
    assert_eq!(b0.before, ["h1"]);
    assert_eq!(b0.after, ["m1", "m2", "m3"]);
    assert_eq!((b1.index, b1.start_line), (1, 14));
    assert_eq!(b1.mine, ["MINE8"]);
    assert_eq!(b1.before, ["m3", "m4", "m5"]);
    assert_eq!(b1.after, ["t1"]);

    // Wrong fingerprint and incomplete choices: refused, file untouched.
    let before = std::fs::read(Path::new(&b).join("f.txt")).unwrap();
    let both_choices = [choice(0, "mine", None), choice(1, "theirs", None)];
    let err = cf::resolve_blocks(&b, "f.txt", "0000", &both_choices).await.unwrap_err();
    assert_eq!(CommandErrorOf::message(err), "文件在外部被修改过，请重新打开");
    let err = cf::resolve_blocks(&b, "f.txt", &detail.fingerprint, &[choice(0, "mine", None)]).await;
    assert!(err.is_err());
    assert_eq!(std::fs::read(Path::new(&b).join("f.txt")).unwrap(), before);
    assert_eq!(ops::status(&b).await.unwrap()[0].status_code, "conflicted");

    // Mixed choices.
    let choices = [choice(0, "both", None), choice(1, "manual", Some("X\nY"))];
    cf::resolve_blocks(&b, "f.txt", &detail.fingerprint, &choices).await.unwrap();
    let content = std::fs::read(Path::new(&b).join("f.txt")).unwrap();
    assert_eq!(content, b"h1\nMINE2\nTHEIRS2\nm1\nm2\nm3\nm4\nm5\nX\nY\nt1\n");
    let entries = ops::status(&b).await.unwrap();
    assert_eq!(entries.len(), 1, "{entries:?}");
    assert_eq!((entries[0].path.as_str(), entries[0].status_code.as_str()), ("f.txt", "modified"));
    assert!(entries[0].conflict_files.is_empty());
    for helper in ["f.txt.mine", "f.txt.r1", "f.txt.r2"] {
        assert!(!Path::new(&b).join(helper).exists(), "{helper} should be gone");
    }
}

/// `CommandError` message of an `SvnError`, as the frontend sees it.
struct CommandErrorOf;
impl CommandErrorOf {
    fn message(error: super::SvnError) -> String {
        super::error::CommandError::from(error).message
    }
}

#[tokio::test]
async fn text_conflict_without_base_section_and_mine_theirs_choices() {
    if !tools_available() {
        return;
    }
    let fx = Fixture::new();
    let (_a, b) = conflict_pair(&fx, &[("f.txt", b"one\ntwo\n", b"one\nT\n", b"one\nM\n")]);
    // Rewrite the conflict markers the way merge-style (no base) output looks.
    let file = Path::new(&b).join("f.txt");
    std::fs::write(&file, "top\n<<<<<<< .mine\nM1\nM2\n=======\nT1\n>>>>>>> .r2\nbottom\n").unwrap();
    let detail = cf::conflict_detail(&b, "f.txt").await.unwrap();
    assert_eq!(detail.blocks.len(), 1);
    assert_eq!(detail.blocks[0].base, None);
    assert_eq!(detail.blocks[0].mine, ["M1", "M2"]);
    assert_eq!(detail.blocks[0].start_line, 2);
    cf::resolve_blocks(&b, "f.txt", &detail.fingerprint, &[choice(0, "theirs", None)]).await.unwrap();
    assert_eq!(std::fs::read_to_string(&file).unwrap(), "top\nT1\nbottom\n");
    assert_eq!(ops::status(&b).await.unwrap()[0].status_code, "modified");
}

#[tokio::test]
async fn crlf_chinese_conflict_keeps_line_endings() {
    if !tools_available() {
        return;
    }
    let fx = Fixture::new();
    let (_a, b) = conflict_pair(
        &fx,
        &[(
            "说明.txt",
            "头\r\n中文行\r\n尾\r\n".as_bytes(),
            "头\r\n他们的\r\n尾\r\n".as_bytes(),
            "头\r\n我的\r\n尾\r\n".as_bytes(),
        )],
    );
    let detail = cf::conflict_detail(&b, "说明.txt").await.unwrap();
    assert_eq!(detail.kind, "text");
    assert_eq!(detail.line_ending, "crlf");
    assert_eq!(detail.blocks.len(), 1);
    assert_eq!(detail.blocks[0].mine, ["我的"]);
    assert_eq!(detail.blocks[0].theirs, ["他们的"]);
    assert_eq!(detail.blocks[0].before, ["头"]);
    assert_eq!(detail.blocks[0].after, ["尾"]);
    cf::resolve_blocks(&b, "说明.txt", &detail.fingerprint, &[choice(0, "manual", Some("合并\n两行"))])
        .await
        .unwrap();
    let content = std::fs::read(Path::new(&b).join("说明.txt")).unwrap();
    assert_eq!(content, "头\r\n合并\r\n两行\r\n尾\r\n".as_bytes());
}

#[tokio::test]
async fn conflict_at_end_of_file_without_trailing_newline() {
    if !tools_available() {
        return;
    }
    let fx = Fixture::new();
    let (_a, b) = conflict_pair(&fx, &[("f.txt", b"top\nend", b"top\nTHEIRS", b"top\nMINE")]);
    let detail = cf::conflict_detail(&b, "f.txt").await.unwrap();
    assert_eq!(detail.blocks.len(), 1);
    assert_eq!(detail.blocks[0].mine, ["MINE"]);
    assert_eq!(detail.blocks[0].theirs, ["THEIRS"]);
    cf::resolve_blocks(&b, "f.txt", &detail.fingerprint, &[choice(0, "both", None)]).await.unwrap();
    assert_eq!(std::fs::read(Path::new(&b).join("f.txt")).unwrap(), b"top\nMINE\nTHEIRS");
}

#[tokio::test]
async fn binary_and_non_utf8_conflicts_are_not_editable() {
    if !tools_available() {
        return;
    }
    let fx = Fixture::new();
    let (_a, b) = conflict_pair(
        &fx,
        &[
            ("data.bin", b"\0\x01\x02", b"\0\x09", b"\0\x07"),
            ("t.txt", b"a\nb\n", b"a\nT\n", b"a\nM\n"),
        ],
    );
    let detail = cf::conflict_detail(&b, "data.bin").await.unwrap();
    assert_eq!(detail.kind, "binary");
    assert!(!detail.editable && detail.blocks.is_empty());
    let entries = ops::status(&b).await.unwrap();
    assert_eq!(entries.iter().find(|e| e.path == "data.bin").unwrap().conflict_kind.as_deref(), Some("text"));

    // Text with markers but invalid UTF-8: only whole-file choices.
    std::fs::write(
        Path::new(&b).join("t.txt"),
        b"a\n<<<<<<< .mine\n\xe9\xe8\n=======\nT\n>>>>>>> .r2\n",
    )
    .unwrap();
    let detail = cf::conflict_detail(&b, "t.txt").await.unwrap();
    assert_eq!(detail.kind, "text");
    assert!(!detail.editable && detail.blocks.is_empty());
    assert!(cf::resolve_blocks(&b, "t.txt", &detail.fingerprint, &[choice(0, "mine", None)]).await.is_err());

    // A text conflict whose file has no markers at all is binary.
    std::fs::write(Path::new(&b).join("t.txt"), "plain\n").unwrap();
    assert_eq!(cf::conflict_detail(&b, "t.txt").await.unwrap().kind, "binary");
    // Not conflicted at all.
    let err = cf::conflict_detail(&b, ".").await.unwrap_err();
    assert!(CommandErrorOf::message(err).contains("没有冲突"));
}

#[tokio::test]
async fn resolve_accepts_for_text_conflicts() {
    if !tools_available() {
        return;
    }
    let fx = Fixture::new();
    let base: &[u8] = b"top\nf1\nf2\nf3\nc1\nm1\nm2\nm3\nbottom\n";
    let theirs: &[u8] = b"top\nf1\nf2\nf3\nc1-T\nm1\nm2\nm3\nbottom-T\n";
    let mine: &[u8] = b"top-M\nf1\nf2\nf3\nc1-M\nm1\nm2\nm3\nbottom\n";
    let names = ["f-working", "f-base", "f-mine-full", "f-theirs-full", "f-mine-conflict", "f-theirs-conflict"];
    let files: Vec<ConflictFile> = names.iter().map(|n| (*n, base, theirs, mine)).collect();
    let (_a, b) = conflict_pair(&fx, &files);
    let marked = std::fs::read_to_string(Path::new(&b).join("f-working")).unwrap();
    assert!(marked.contains("<<<<<<<"));

    let expected: [(&str, &str); 6] = [
        ("working", &marked),
        ("base", "top\nf1\nf2\nf3\nc1\nm1\nm2\nm3\nbottom\n"),
        ("mine-full", "top-M\nf1\nf2\nf3\nc1-M\nm1\nm2\nm3\nbottom\n"),
        ("theirs-full", "top\nf1\nf2\nf3\nc1-T\nm1\nm2\nm3\nbottom-T\n"),
        ("mine-conflict", "top-M\nf1\nf2\nf3\nc1-M\nm1\nm2\nm3\nbottom-T\n"),
        ("theirs-conflict", "top-M\nf1\nf2\nf3\nc1-T\nm1\nm2\nm3\nbottom-T\n"),
    ];
    for (accept, content) in expected {
        let file = format!("f-{accept}");
        cf::resolve_with(&b, &s(&[&file]), accept, |_| Ok(())).await.unwrap_or_else(|e| panic!("{accept}: {e}"));
        assert_eq!(std::fs::read_to_string(Path::new(&b).join(&file)).unwrap(), content, "{accept}");
    }
    let entries = ops::status(&b).await.unwrap();
    assert!(entries.iter().all(|e| e.status_code != "conflicted" && e.status_code != "unversioned"), "{entries:?}");

    // Bad input.
    assert!(cf::resolve_with(&b, &s(&["working"]), "nonsense", |_| Ok(())).await.is_err());
    assert!(cf::resolve_with(&b, &[], "working", |_| Ok(())).await.is_err());
    assert!(cf::resolve_with(&b, &s(&["../x"]), "working", |_| Ok(())).await.is_err());
}

/// Working copies where `b`'s `svn:ignore` on each directory conflicts with `a`'s.
fn property_conflict_pair(fx: &Fixture, dirs: &[&str]) -> (String, String) {
    let a = fx.checkout("a");
    let a_path = Path::new(&a);
    for d in dirs {
        std::fs::create_dir(a_path.join(d)).unwrap();
        svn(&["add", d], a_path);
        svn(&["propset", "svn:ignore", "base", d], a_path);
    }
    svn(&["commit", "-m", "base"], a_path);
    let b = fx.checkout("b");
    for d in dirs {
        svn(&["propset", "svn:ignore", "theirs", d], a_path);
        svn(&["propset", "svn:ignore", "mine", d], Path::new(&b));
    }
    svn(&["commit", "-m", "theirs"], a_path);
    svn(&["update", "--accept", "postpone"], Path::new(&b));
    (a, b)
}

#[tokio::test]
async fn property_conflict_detail_and_resolve_accepts() {
    if !tools_available() {
        return;
    }
    let fx = Fixture::new();
    let (_a, b) = property_conflict_pair(&fx, &["d1", "d2", "d3"]);
    let detail = cf::conflict_detail(&b, "d1").await.unwrap();
    assert_eq!((detail.kind.as_str(), detail.operation.as_str()), ("property", "update"));
    assert!(detail.is_dir);
    assert!(!detail.editable && detail.blocks.is_empty() && detail.tree.is_none());
    assert_eq!(detail.props.len(), 1);
    let p = &detail.props[0];
    assert_eq!(p.name, "svn:ignore");
    assert_eq!(p.mine.as_deref(), Some("mine"));
    assert_eq!(p.base.as_deref(), Some("base"));
    assert_eq!(p.theirs.as_deref(), Some("theirs"));

    let entries = ops::status(&b).await.unwrap();
    let d1 = entries.iter().find(|e| e.path == "d1").unwrap();
    assert_eq!(d1.conflict_kind.as_deref(), Some("property"));
    assert_eq!(d1.conflict_kinds, ["property"]);

    for (dir, accept, value) in [("d1", "mine-full", "mine"), ("d2", "theirs-full", "theirs"), ("d3", "base", "base")] {
        cf::resolve_with(&b, &s(&[dir]), accept, |_| Ok(())).await.unwrap();
        let got = svn(&["propget", "svn:ignore", dir], Path::new(&b));
        assert_eq!(got.trim(), value, "{dir} {accept}");
    }
    assert!(ops::status(&b).await.unwrap().iter().all(|e| e.status_code != "conflicted" && e.prop_status != "conflicted"));
}

#[tokio::test]
async fn text_and_property_conflict_on_one_file_lists_both_kinds() {
    if !tools_available() {
        return;
    }
    let fx = Fixture::new();
    let a = fx.checkout("a");
    let a_path = Path::new(&a);
    std::fs::write(a_path.join("f.txt"), "one\n").unwrap();
    svn(&["add", "f.txt"], a_path);
    svn(&["commit", "-m", "base"], a_path);
    let b = fx.checkout("b");
    std::fs::write(a_path.join("f.txt"), "theirs\n").unwrap();
    svn(&["propset", "foo", "theirs", "f.txt"], a_path);
    svn(&["commit", "-m", "theirs"], a_path);
    std::fs::write(Path::new(&b).join("f.txt"), "mine\n").unwrap();
    svn(&["propset", "foo", "mine", "f.txt"], Path::new(&b));
    svn(&["update", "--accept", "postpone"], Path::new(&b));

    let entries = ops::status(&b).await.unwrap();
    let e = entries.iter().find(|e| e.path == "f.txt").unwrap();
    assert_eq!(e.conflict_kind.as_deref(), Some("text"));
    assert_eq!(e.conflict_kinds, ["text", "property"]);
    let detail = cf::conflict_detail(&b, "f.txt").await.unwrap();
    assert_eq!(detail.kind, "text");
    assert_eq!(detail.kinds, ["text", "property"]);
    assert_eq!(detail.blocks.len(), 1);
    assert_eq!(detail.props[0].name, "foo");
    assert_eq!(detail.props[0].theirs.as_deref(), Some("theirs"));
}

/// `b` has a local edit of `f.txt` (and `g.txt`) that the update deletes.
fn tree_conflict_pair(fx: &Fixture) -> (String, String) {
    let a = fx.seeded("a", &[("f.txt", "one\n"), ("g.txt", "g\n"), ("keep.txt", "k\n")]);
    let b = fx.checkout("b");
    let (a_path, b_path) = (Path::new(&a), Path::new(&b));
    svn(&["update"], b_path);
    svn(&["rm", "f.txt", "g.txt"], a_path);
    svn(&["commit", "-m", "remove"], a_path);
    std::fs::write(b_path.join("f.txt"), "local edit\n").unwrap();
    std::fs::write(b_path.join("g.txt"), "local edit g\n").unwrap();
    svn(&["update", "--accept", "postpone"], b_path);
    (a, b)
}

#[tokio::test]
async fn tree_conflict_detail_keep_and_accept_delete() {
    if !tools_available() {
        return;
    }
    let fx = Fixture::new();
    let (_a, b) = tree_conflict_pair(&fx);

    let detail = cf::conflict_detail(&b, "f.txt").await.unwrap();
    assert_eq!(detail.kind, "tree");
    assert_eq!(detail.operation, "update");
    assert!(detail.can_accept_delete && !detail.editable && detail.blocks.is_empty());
    let tree = detail.tree.unwrap();
    assert_eq!((tree.reason.as_str(), tree.action.as_str()), ("edit", "delete"));
    assert_eq!((tree.victim_kind.as_str(), tree.incoming_kind.as_str()), ("file", "none"));
    assert_eq!(tree.description, "local file edit, incoming file delete or move upon update");
    let entries = ops::status(&b).await.unwrap();
    let e = entries.iter().find(|e| e.path == "f.txt").unwrap();
    assert_eq!(e.conflict_kind.as_deref(), Some("tree"));
    assert_eq!(e.conflict_kinds, ["tree"]);

    // Other accept options do not apply to tree conflicts.
    let err = cf::resolve_with(&b, &s(&["f.txt"]), "theirs-full", |_| Ok(())).await.unwrap_err();
    let err = super::error::CommandError::from(err);
    assert_eq!(err.message, "这个冲突不支持该处理方式");
    assert_eq!(format!("{:?}", err.kind), "Other");

    // keep: the file stays, scheduled as an addition with history.
    let kept = cf::resolve_tree_with(&b, "f.txt", "keep", |_| panic!("keep must not trash")).await.unwrap();
    assert!(!kept.trashed);
    let status = svn(&["status", "f.txt"], Path::new(&b));
    assert!(status.starts_with("A  +"), "{status}");
    assert_eq!(std::fs::read_to_string(Path::new(&b).join("f.txt")).unwrap(), "local edit\n");

    // accept_delete: a copy goes to the trash first, then the file is gone.
    let trashed = std::sync::Mutex::new(Vec::<(String, String)>::new());
    let result = cf::resolve_tree_with(&b, "g.txt", "accept_delete", |p| {
        let name = p.file_name().unwrap().to_string_lossy().into_owned();
        trashed.lock().unwrap().push((name, std::fs::read_to_string(p).map_err(|e| e.to_string())?));
        Ok(())
    })
    .await
    .unwrap();
    assert!(result.trashed);
    assert_eq!(*trashed.lock().unwrap(), vec![("g.txt".to_string(), "local edit g\n".to_string())]);
    assert!(!Path::new(&b).join("g.txt").exists());
    let entries = ops::status(&b).await.unwrap();
    assert!(entries.iter().all(|e| e.path != "g.txt"), "{entries:?}");

    // A failing trash stops everything: nothing is resolved.
    let (fx2, _) = (Fixture::new(), ());
    let (_a2, b2) = tree_conflict_pair(&fx2);
    let err = cf::resolve_tree_with(&b2, "f.txt", "accept_delete", |_| Err("no trash".into())).await.unwrap_err();
    assert!(CommandErrorOf::message(err).contains("回收站"));
    assert!(Path::new(&b2).join("f.txt").exists());
    assert_eq!(cf::conflict_detail(&b2, "f.txt").await.unwrap().kind, "tree");
}

#[tokio::test]
async fn accept_delete_is_refused_for_other_tree_conflicts() {
    if !tools_available() {
        return;
    }
    let fx = Fixture::new();
    let a = fx.seeded("a", &[("f.txt", "one\n")]);
    let b = fx.checkout("b");
    let (a_path, b_path) = (Path::new(&a), Path::new(&b));
    svn(&["update"], b_path);
    std::fs::write(a_path.join("f.txt"), "theirs\n").unwrap();
    svn(&["commit", "-m", "edit"], a_path);
    svn(&["rm", "f.txt"], b_path);
    svn(&["update", "--accept", "postpone"], b_path);

    let detail = cf::conflict_detail(&b, "f.txt").await.unwrap();
    assert_eq!(detail.kind, "tree");
    assert!(!detail.can_accept_delete);
    let tree = detail.tree.unwrap();
    assert_eq!((tree.reason.as_str(), tree.action.as_str()), ("delete", "edit"));
    let err = cf::resolve_tree_with(&b, "f.txt", "accept_delete", |_| panic!("must not trash")).await.unwrap_err();
    assert!(CommandErrorOf::message(err).contains("不能用"));
    assert!(cf::resolve_tree_with(&b, "f.txt", "other", |_| Ok(())).await.is_err());
    assert_eq!(cf::conflict_detail(&b, "f.txt").await.unwrap().kind, "tree");
}

type Trashed = std::sync::Mutex<Vec<(String, String)>>;

fn recording(log: &Trashed) -> impl Fn(&Path) -> Result<(), String> + '_ {
    move |p| {
        let name = p.file_name().unwrap().to_string_lossy().into_owned();
        log.lock().unwrap().push((name, std::fs::read_to_string(p).map_err(|e| e.to_string())?));
        Ok(())
    }
}

#[tokio::test]
async fn full_replacements_trash_the_local_version_first() {
    if !tools_available() {
        return;
    }
    let fx = Fixture::new();
    let base: &[u8] = b"top\nc\nbottom\n";
    let (_a, b) = conflict_pair(
        &fx,
        &[
            ("t.txt", base, b"top\nc-T\nbottom\n", b"top\nc-M\nbottom\n"),
            ("u.txt", base, b"top\nc-T\nbottom\n", b"top\nc-M\nbottom\n"),
            ("m.txt", base, b"top\nc-T\nbottom\n", b"top\nc-M\nbottom\n"),
        ],
    );
    // theirs-full: the .mine file goes to the trash under the original name.
    let log = Trashed::default();
    let r = cf::resolve_with(&b, &s(&["t.txt"]), "theirs-full", recording(&log)).await.unwrap();
    assert!(r.trashed);
    assert_eq!(*log.lock().unwrap(), vec![("t.txt".to_string(), "top\nc-M\nbottom\n".to_string())]);
    assert_eq!(std::fs::read_to_string(Path::new(&b).join("t.txt")).unwrap(), "top\nc-T\nbottom\n");
    // base too.
    let log = Trashed::default();
    assert!(cf::resolve_with(&b, &s(&["u.txt"]), "base", recording(&log)).await.unwrap().trashed);
    assert_eq!(log.lock().unwrap()[0].0, "u.txt");
    // mine-full never touches the trash.
    let r = cf::resolve_with(&b, &s(&["m.txt"]), "mine-full", |_| panic!("must not trash")).await.unwrap();
    assert!(!r.trashed);

    // A failing trash changes nothing.
    let fx2 = Fixture::new();
    let (_a2, b2) = conflict_pair(&fx2, &[("t.txt", base, b"top\nc-T\nbottom\n", b"top\nc-M\nbottom\n")]);
    let err = cf::resolve_with(&b2, &s(&["t.txt"]), "theirs-full", |_| Err("no trash".into())).await.unwrap_err();
    assert!(CommandErrorOf::message(err).contains("回收站"));
    assert_eq!(cf::conflict_detail(&b2, "t.txt").await.unwrap().kind, "text");
    assert!(Path::new(&b2).join("t.txt.mine").exists());
}

#[tokio::test]
async fn property_theirs_full_trashes_the_current_value_in_a_named_file() {
    if !tools_available() {
        return;
    }
    let fx = Fixture::new();
    let (_a, b) = property_conflict_pair(&fx, &["settlement"]);
    let log = Trashed::default();
    let r = cf::resolve_with(&b, &s(&["settlement"]), "theirs-full", recording(&log)).await.unwrap();
    assert!(r.trashed);
    let got = log.lock().unwrap().clone();
    assert_eq!(got.len(), 1);
    assert_eq!(got[0].0, "settlement-svn_ignore.txt");
    assert_eq!(got[0].1.trim(), "mine");
    assert_eq!(svn(&["propget", "svn:ignore", "settlement"], Path::new(&b)).trim(), "theirs");
}

#[tokio::test]
async fn binary_conflict_sizes_and_prop_resolve_with_a_manual_value() {
    if !tools_available() {
        return;
    }
    let fx = Fixture::new();
    let (_a, b) = conflict_pair(&fx, &[("data.bin", b"\0\x01\x02", b"\0\x09\x09\x09", b"\0\x07")]);
    let d = cf::conflict_detail(&b, "data.bin").await.unwrap();
    assert_eq!(d.kind, "binary");
    assert_eq!(d.mine_size, Some(2));
    assert_eq!(d.theirs_size, Some(4));

    let fx2 = Fixture::new();
    let (_a2, b2) = property_conflict_pair(&fx2, &["d1"]);
    cf::resolve_prop(&b2, "d1", "svn:ignore", "build\n*.log\ndist\n").await.unwrap();
    assert_eq!(svn(&["propget", "svn:ignore", "d1"], Path::new(&b2)).trim_end(), "build\n*.log\ndist");
    assert!(ops::status(&b2).await.unwrap().iter().all(|e| e.prop_status != "conflicted"));
    assert!(cf::resolve_prop(&b2, "d1", "--bad", "x").await.is_err());
    assert!(cf::resolve_prop(&b2, "../x", "svn:ignore", "x").await.is_err());
}

#[tokio::test]
async fn tree_conflict_restore_and_both_added() {
    if !tools_available() {
        return;
    }
    let fx = Fixture::new();
    let a = fx.seeded("a", &[("f.txt", "one\n"), ("keep.txt", "k\n")]);
    let b = fx.checkout("b");
    let (a_path, b_path) = (Path::new(&a), Path::new(&b));
    svn(&["update"], b_path);
    // Local delete, incoming edit.
    std::fs::write(a_path.join("f.txt"), "theirs\n").unwrap();
    svn(&["commit", "-m", "edit"], a_path);
    svn(&["rm", "f.txt"], b_path);
    // Both sides add the same name (one of them unversioned locally, one added).
    std::fs::write(a_path.join("n.txt"), "SRV\n").unwrap();
    std::fs::write(a_path.join("m.txt"), "SRV-M\n").unwrap();
    svn(&["add", "n.txt", "m.txt"], a_path);
    svn(&["commit", "-m", "add"], a_path);
    std::fs::write(b_path.join("n.txt"), "LOCAL\n").unwrap();
    std::fs::write(b_path.join("m.txt"), "LOCAL-M\n").unwrap();
    svn(&["add", "m.txt"], b_path);
    svn(&["update", "--accept", "postpone"], b_path);

    let d = cf::conflict_detail(&b, "f.txt").await.unwrap();
    let t = d.tree.unwrap();
    assert_eq!((t.reason.as_str(), t.action.as_str()), ("delete", "edit"));
    assert!(!d.can_accept_delete);
    assert!(cf::resolve_tree_with(&b, "f.txt", "use_theirs", |_| panic!("no trash")).await.is_err());
    let r = cf::resolve_tree_with(&b, "f.txt", "restore", |_| panic!("restore must not trash")).await.unwrap();
    assert!(!r.trashed);
    assert_eq!(std::fs::read_to_string(b_path.join("f.txt")).unwrap(), "theirs\n");

    // unversioned + incoming add: keep makes it a replacement carrying the local content.
    let t = cf::conflict_detail(&b, "n.txt").await.unwrap().tree.unwrap();
    assert_eq!(t.action, "add");
    assert!(cf::resolve_tree_with(&b, "n.txt", "restore", |_| Ok(())).await.is_err());
    cf::resolve_tree_with(&b, "n.txt", "keep", |_| panic!("keep must not trash")).await.unwrap();
    let st = svn(&["status", "n.txt"], b_path);
    assert!(st.starts_with('R'), "{st}");
    assert_eq!(std::fs::read_to_string(b_path.join("n.txt")).unwrap(), "LOCAL\n");

    // added + incoming add: take the server's, the local content goes to the trash first.
    let log = Trashed::default();
    let r = cf::resolve_tree_with(&b, "m.txt", "use_theirs", recording(&log)).await.unwrap();
    assert!(r.trashed);
    assert_eq!(*log.lock().unwrap(), vec![("m.txt".to_string(), "LOCAL-M\n".to_string())]);
    assert_eq!(std::fs::read_to_string(b_path.join("m.txt")).unwrap(), "SRV-M\n");
    assert!(ops::status(&b).await.unwrap().iter().all(|e| e.status_code != "conflicted"));
}

async fn codes(wc: &str) -> Vec<(String, String)> {
    let mut v: Vec<_> = ops::status(wc).await.unwrap().into_iter().map(|e| (e.path, e.status_code)).collect();
    v.sort();
    v
}

fn has(list: &[(String, String)], path: &str, code: &str) -> bool {
    list.contains(&(path.to_string(), code.to_string()))
}

#[tokio::test]
async fn revert_root_with_only_property_change_keeps_file_changes() {
    if !tools_available() {
        return;
    }
    let fx = Fixture::new();
    let wc = fx.seeded("wc", &[("a.txt", "a\n")]);
    let p = Path::new(&wc);
    svn(&["propset", "svn:ignore", "*.log", "."], p);
    std::fs::write(p.join("a.txt"), "changed\n").unwrap();
    ops::revert(&wc, &s(&["."])).await.unwrap();
    let c = codes(&wc).await;
    assert!(!c.iter().any(|(path, _)| path == "."), "{c:?}");
    assert!(has(&c, "a.txt", "modified"), "{c:?}");
    assert_eq!(std::fs::read_to_string(p.join("a.txt")).unwrap(), "changed\n");
}

#[tokio::test]
async fn revert_subdir_property_keeps_children_and_chinese_dir_works() {
    if !tools_available() {
        return;
    }
    let fx = Fixture::new();
    let wc = fx.checkout("wc");
    let p = Path::new(&wc);
    for d in ["d", "中文目录"] {
        std::fs::create_dir(p.join(d)).unwrap();
        std::fs::write(p.join(d).join("x.txt"), "x\n").unwrap();
        svn(&["add", d], p);
    }
    svn(&["commit", "-m", "seed"], p);
    svn(&["update"], p);
    for d in ["d", "中文目录"] {
        svn(&["propset", "svn:ignore", "*.log", d], p);
        std::fs::write(p.join(d).join("x.txt"), "changed\n").unwrap();
    }
    ops::revert(&wc, &s(&["d", "中文目录"])).await.unwrap();
    let c = codes(&wc).await;
    assert!(!has(&c, "d", "normal") && !c.iter().any(|(path, _)| path == "d" || path == "中文目录"), "{c:?}");
    assert!(has(&c, "d/x.txt", "modified"), "{c:?}");
    assert!(has(&c, "中文目录/x.txt", "modified"), "{c:?}");
}

#[tokio::test]
async fn revert_added_and_deleted_dirs_are_recursive() {
    if !tools_available() {
        return;
    }
    let fx = Fixture::new();
    let wc = fx.checkout("wc");
    let p = Path::new(&wc);
    std::fs::create_dir(p.join("d")).unwrap();
    std::fs::write(p.join("d/x.txt"), "x\n").unwrap();
    svn(&["add", "d"], p);
    svn(&["commit", "-m", "seed"], p);
    svn(&["update"], p);

    std::fs::create_dir(p.join("nd")).unwrap();
    std::fs::write(p.join("nd/y.txt"), "y\n").unwrap();
    svn(&["add", "nd"], p);
    ops::revert(&wc, &s(&["nd"])).await.unwrap();
    let c = codes(&wc).await;
    assert!(has(&c, "nd", "unversioned"), "{c:?}");

    svn(&["rm", "d"], p);
    ops::revert(&wc, &s(&["d"])).await.unwrap();
    assert!(!codes(&wc).await.iter().any(|(path, _)| path.starts_with("d/") || path == "d"));
    assert!(p.join("d/x.txt").exists());
}

#[tokio::test]
async fn revert_mixed_files_and_directories_in_one_call() {
    if !tools_available() {
        return;
    }
    let fx = Fixture::new();
    let wc = fx.checkout("wc");
    let p = Path::new(&wc);
    for d in ["d", "e"] {
        std::fs::create_dir(p.join(d)).unwrap();
        std::fs::write(p.join(d).join("x.txt"), "x\n").unwrap();
    }
    std::fs::write(p.join("a.txt"), "a\n").unwrap();
    svn(&["add", "d", "e", "a.txt"], p);
    svn(&["commit", "-m", "seed"], p);
    svn(&["update"], p);

    std::fs::write(p.join("a.txt"), "changed\n").unwrap();
    svn(&["propset", "svn:ignore", "*.log", "d"], p);
    std::fs::write(p.join("d/x.txt"), "changed\n").unwrap();
    svn(&["rm", "e"], p);
    std::fs::create_dir(p.join("nd")).unwrap();
    std::fs::write(p.join("nd/y.txt"), "y\n").unwrap();
    svn(&["add", "nd"], p);

    ops::revert(&wc, &s(&["a.txt", "d", "e", "nd"])).await.unwrap();
    let c = codes(&wc).await;
    assert!(!has(&c, "a.txt", "modified"), "{c:?}");
    assert!(has(&c, "d/x.txt", "modified"), "{c:?}");
    assert!(!c.iter().any(|(path, _)| path == "d" || path.starts_with("e")), "{c:?}");
    assert!(has(&c, "nd", "unversioned"), "{c:?}");
}

#[tokio::test]
async fn precommit_check_finds_secret_debug_large_and_unadded_files() {
    if !tools_available() {
        return;
    }
    let fx = Fixture::new();
    let wc = fx.checkout("wc");
    let wc_path = Path::new(&wc);
    std::fs::create_dir_all(wc_path.join("src")).unwrap();
    std::fs::write(wc_path.join("src/App.java"), "class App {\n  void run() {}\n}\n").unwrap();
    svn(&["add", "src"], wc_path);
    svn(&["commit", "-m", "seed"], wc_path);
    svn(&["update"], wc_path);

    std::fs::write(
        wc_path.join("src/App.java"),
        "class App {\n  void run() {}\n  void dbg() { System.out.println(\"hi\"); }\n}\n",
    )
    .unwrap();
    let secret = ["sk_", "live_", "0123456789abcdefXYZ9"].concat();
    std::fs::write(wc_path.join("src/配置.properties"), format!("name=app\ngateway.secret={secret}\n")).unwrap();
    std::fs::write(wc_path.join("src/大文件.bin"), vec![0u8; 6 * 1024 * 1024]).unwrap();
    std::fs::write(wc_path.join("src/notes.txt"), "not added\n").unwrap();
    std::fs::write(wc_path.join("src/build.log"), "ignored\n").unwrap();
    svn(&["add", "src/配置.properties", "src/大文件.bin"], wc_path);
    svn(&["propset", "svn:ignore", "*.log", "src"], wc_path);

    let files = s(&["src/App.java", "src/配置.properties", "src/大文件.bin"]);
    let report = ops::precommit_check(&wc, &files, None).await.unwrap();
    let got: Vec<_> = report
        .findings
        .iter()
        .map(|f| (f.kind, f.file.as_str(), f.line, f.size, f.sibling.as_deref()))
        .collect();
    assert_eq!(
        got,
        vec![
            ("secret", "src/配置.properties", Some(2), None, None),
            ("debug", "src/App.java", Some(3), None, None),
            ("large", "src/大文件.bin", None, Some(6 * 1024 * 1024), None),
            ("unadded", "src/notes.txt", None, None, Some("src/App.java")),
        ]
    );
    assert_eq!(report.findings[0].rule.as_deref(), Some("sk_live_"));
    assert_eq!(report.findings[0].excerpt.as_deref(), Some("gateway.secret=sk_live_••••••••XYZ9"));
    let json = serde_json::to_string(&report).unwrap();
    assert!(!json.contains(&secret), "secret value leaked: {json}");
    assert_eq!(report.findings[1].excerpt.as_deref(), Some("void dbg() { System.out.println(\"hi\"); }"));

    // Deleted files and directories are skipped.
    svn(&["rm", "--force", "src/App.java"], wc_path);
    let report = ops::precommit_check(&wc, &s(&["src/App.java", "src"]), None).await.unwrap();
    assert!(report.findings.is_empty(), "{:?}", report.findings);
}

#[tokio::test]
async fn precommit_check_rejects_bad_targets() {
    assert!(ops::precommit_check("/", &[], None).await.is_err());
}
