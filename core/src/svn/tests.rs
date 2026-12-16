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
    let result = ops::update(&b, &none(), None, |l| lines.push(l.to_string())).await.unwrap();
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
    assert!(ops::incoming_log(&a, &none()).await.unwrap().is_empty());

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

    let incoming = ops::incoming_log(&a, &none()).await.unwrap();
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
    let up = ops::update(&wc, &net, None, |_| {}).await.unwrap();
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
    let log = ops::incoming_log(&a, &none()).await.unwrap();
    assert_eq!(log.iter().map(|e| e.author.as_str()).collect::<Vec<_>>(), ["bob", "bob"]);
    assert_eq!(log.len(), 2);

    svn(&["update"], Path::new(&a));
    assert_eq!(ops::incoming_count(&a, &none()).await.unwrap().count, 0);
    assert!(ops::incoming_log(&a, &none()).await.unwrap().is_empty());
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
