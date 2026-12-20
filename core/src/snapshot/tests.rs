// Snapshot tests against throw-away repositories (svnadmin create -> checkout).
// Skipped when svn / svnadmin are not installed.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::process::Command;

use super::capture::{self, Planned};
use super::protect;
use super::query;
use super::restore;
use super::*;
use crate::svn::executor::SvnError;
use crate::svn::net::NetSession;
use crate::svn::operations as ops;

static COUNTER: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);

pub(crate) fn tools_available() -> bool {
    let ok = ["svn", "svnadmin"].iter().all(|t| Command::new(t).arg("--version").output().is_ok());
    if !ok {
        eprintln!("skipping: svn / svnadmin not available");
    }
    ok
}

pub(crate) struct Fixture {
    pub(crate) root: PathBuf,
    pub(crate) url: String,
    pub(crate) env: Env,
}

impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.root);
    }
}

pub(crate) fn svn(args: &[&str], cwd: &Path) -> String {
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
    pub(crate) fn new() -> Self {
        let root = std::env::temp_dir().join(format!(
            "opensvn-snap-{}-{}-{}",
            std::process::id(),
            COUNTER.fetch_add(1, std::sync::atomic::Ordering::SeqCst),
            now_ms()
        ));
        std::fs::create_dir_all(&root).unwrap();
        let repo = root.join("repo");
        let created = Command::new("svnadmin").arg("create").arg(&repo).output().unwrap();
        assert!(created.status.success());
        let env = Env { config_dir: root.join("cfg"), max_file_bytes: DEFAULT_MAX_FILE_BYTES };
        Fixture { url: format!("file://{}", repo.to_str().unwrap()), root, env }
    }

    pub(crate) fn checkout(&self, name: &str) -> String {
        let wc = self.root.join(name);
        svn(&["checkout", &self.url, wc.to_str().unwrap()], &self.root);
        wc.to_str().unwrap().to_string()
    }

    pub(crate) fn seeded(&self, name: &str, files: &[(&str, &str)]) -> String {
        let wc = self.checkout(name);
        for (file, content) in files {
            let full = Path::new(&wc).join(file);
            std::fs::create_dir_all(full.parent().unwrap()).unwrap();
            std::fs::write(&full, content).unwrap();
            svn(&["add", "--parents", file], Path::new(&wc));
        }
        svn(&["commit", "-m", "seed"], Path::new(&wc));
        svn(&["update"], Path::new(&wc));
        wc
    }
}

pub(crate) fn s(items: &[&str]) -> Vec<String> {
    items.iter().map(|i| i.to_string()).collect()
}

pub(crate) fn read(wc: &str, file: &str) -> String {
    std::fs::read_to_string(Path::new(wc).join(file)).unwrap()
}

pub(crate) fn write(wc: &str, file: &str, content: &str) {
    std::fs::write(Path::new(wc).join(file), content).unwrap();
}

/// `svn status` code column ("M", "A", "D", "?", "C" ...) of one path, "" when clean.
pub(crate) fn code(wc: &str, file: &str) -> String {
    let out = svn(&["status", "--", file], Path::new(wc));
    out.lines()
        .find(|l| !l.trim().is_empty() && !l.starts_with("---"))
        .map(|l| l.chars().take(1).collect::<String>().trim().to_string())
        .unwrap_or_default()
}

pub(crate) fn none() -> NetSession {
    NetSession::none()
}

// 1 ------------------------------------------------------------------------------------

#[tokio::test]
async fn revert_then_restore_brings_back_content_and_status() {
    if !tools_available() {
        return;
    }
    let fx = Fixture::new();
    let wc = fx.seeded("wc", &[("a.txt", "a1\n"), ("中文.txt", "中一\n"), ("d.txt", "d1\n"), ("keep.txt", "k\n")]);
    write(&wc, "a.txt", "a2 local\n");
    write(&wc, "中文.txt", "中二 本地\n");
    svn(&["delete", "d.txt"], Path::new(&wc));
    write(&wc, "added.txt", "new file\n");
    svn(&["add", "added.txt"], Path::new(&wc));
    write(&wc, "keep.txt", "untouched change\n");

    let files = s(&["a.txt", "中文.txt", "d.txt", "added.txt"]);
    let id = protect::revert(&fx.env, &wc, &files, false).await.unwrap().expect("a snapshot id");
    assert_eq!(read(&wc, "a.txt"), "a1\n");
    assert_eq!(read(&wc, "中文.txt"), "中一\n");
    assert_eq!(code(&wc, "d.txt"), "");
    assert_eq!(code(&wc, "added.txt"), "?");
    assert_eq!(code(&wc, "keep.txt"), "M");

    let list = query::list(&fx.env, &wc);
    assert_eq!(list.len(), 1);
    assert_eq!((list[0].kind.as_str(), list[0].title.as_str()), ("revert", "还原 4 个文件"));
    assert_eq!((list[0].files_count, list[0].changed_later_count, list[0].unsaved_count), (4, 0, 0));
    assert!(list[0].bytes > 0 && !list[0].undoable);

    let detail = query::detail(&fx.env, &wc, &id).await.unwrap();
    let action = |p: &str| detail.files.iter().find(|f| f.path == p).unwrap().restore_action.clone();
    assert_eq!(
        (action("a.txt"), action("d.txt"), action("added.txt")),
        ("write".to_string(), "delete".to_string(), "write_add".to_string())
    );

    let result = restore::restore(&fx.env, &wc, &id, &[], &HashMap::new(), None).await.unwrap();
    assert_eq!((result.restored, result.failed, result.kept), (4, 0, 0), "{result:?}");
    assert_eq!(read(&wc, "a.txt"), "a2 local\n");
    assert_eq!(read(&wc, "中文.txt"), "中二 本地\n");
    assert_eq!(read(&wc, "added.txt"), "new file\n");
    assert_eq!(code(&wc, "a.txt"), "M");
    assert_eq!(code(&wc, "中文.txt"), "M");
    assert_eq!(code(&wc, "d.txt"), "D");
    assert_eq!(code(&wc, "added.txt"), "A");
}

#[tokio::test]
async fn reverting_a_directory_snapshots_what_svn_reverts() {
    if !tools_available() {
        return;
    }
    let fx = Fixture::new();
    let wc = fx.seeded("wc", &[("base.txt", "b\n")]);
    std::fs::create_dir_all(Path::new(&wc).join("newdir")).unwrap();
    write(&wc, "newdir/in.txt", "inside\n");
    svn(&["add", "newdir"], Path::new(&wc));
    let id = protect::revert(&fx.env, &wc, &s(&["newdir"]), false).await.unwrap().unwrap();
    assert_eq!(code(&wc, "newdir"), "?");
    let (_, manifest) = load(&fx.env.config_dir, &wc, &id).unwrap();
    assert_eq!(manifest.files.len(), 2);
    let result = restore::restore(&fx.env, &wc, &id, &[], &HashMap::new(), None).await.unwrap();
    assert_eq!(result.failed, 0, "{result:?}");
    assert_eq!(code(&wc, "newdir"), "A");
    assert_eq!(code(&wc, "newdir/in.txt"), "A");
    assert_eq!(read(&wc, "newdir/in.txt"), "inside\n");
}

// 2 ------------------------------------------------------------------------------------

#[tokio::test]
async fn deleted_untracked_files_come_back_and_stay_untracked_and_big_ones_are_not_stored() {
    if !tools_available() {
        return;
    }
    let mut fx = Fixture::new();
    fx.env.max_file_bytes = 20;
    let wc = fx.seeded("wc", &[("base.txt", "b\n")]);
    write(&wc, "tiny.log", "tiny\n");
    write(&wc, "big.hprof", &"x".repeat(100));
    let remove = |p: &Path| std::fs::remove_file(p).map_err(|e| e.to_string());
    let id = protect::delete_unversioned_with(&fx.env, &wc, &s(&["tiny.log", "big.hprof"]), remove, false)
        .await
        .unwrap()
        .unwrap();
    assert!(!Path::new(&wc).join("tiny.log").exists());

    let list = query::list(&fx.env, &wc);
    assert_eq!(list[0].title, "删除 2 个未跟踪文件");
    assert_eq!((list[0].files_count, list[0].unsaved_count), (2, 1));
    let detail = query::detail(&fx.env, &wc, &id).await.unwrap();
    let big = detail.files.iter().find(|f| f.path == "big.hprof").unwrap();
    assert_eq!((big.stored, big.size), (false, 100));
    let preview = query::preview(&fx.env, &wc, &id, "big.hprof", "then").await;
    assert!(matches!(preview, Err(SvnError::Refused(_))));
    let tiny = query::preview(&fx.env, &wc, &id, "tiny.log", "then").await.unwrap();
    assert_eq!((tiny.added, tiny.removed), (1, 0));
    assert_eq!(tiny.hunks[0].lines[0].text, "tiny");

    let result = restore::restore(&fx.env, &wc, &id, &[], &HashMap::new(), None).await.unwrap();
    assert_eq!((result.restored, result.failed), (1, 1), "{result:?}");
    assert_eq!(read(&wc, "tiny.log"), "tiny\n");
    assert_eq!(code(&wc, "tiny.log"), "?");
    let failed = result.files.iter().find(|f| f.status == "failed").unwrap();
    assert_eq!(failed.path, "big.hprof");
    assert!(failed.message.as_deref().unwrap().contains("没有存快照"));
}

// 3 ------------------------------------------------------------------------------------

#[tokio::test]
async fn whole_file_conflict_replacement_restores_my_version_as_a_plain_modification() {
    if !tools_available() {
        return;
    }
    let fx = Fixture::new();
    let a = fx.seeded("a", &[("f.txt", "one\n")]);
    let b = fx.checkout("b");
    write(&a, "f.txt", "from A\n");
    svn(&["commit", "-m", "A edits"], Path::new(&a));
    write(&b, "f.txt", "from B local\n");
    // The update itself keeps a snapshot of the local change.
    let (updated, update_id) =
        protect::update(&fx.env, &b, None, &none(), None, |_| {}, false).await.unwrap();
    assert_eq!(updated.conflicts, vec!["f.txt".to_string()]);
    assert!(update_id.is_some());
    assert_eq!(code(&b, "f.txt"), "C");

    let trash = |_: &Path| Ok(());
    let (_, id) = protect::resolve_with(&fx.env, &b, &s(&["f.txt"]), "theirs-full", trash, false).await.unwrap();
    let id = id.expect("snapshot");
    assert_eq!(read(&b, "f.txt"), "from A\n");
    assert_eq!(code(&b, "f.txt"), "");
    let (_, manifest) = load(&fx.env.config_dir, &b, &id).unwrap();
    assert_eq!((manifest.kind.as_str(), manifest.title.as_str()), ("conflict", "整个文件用服务器的"));
    assert_eq!(manifest.files[0].status_before, "conflicted");

    let result = restore::restore(&fx.env, &b, &id, &s(&["f.txt"]), &HashMap::new(), None).await.unwrap();
    assert_eq!((result.restored, result.failed), (1, 0), "{result:?}");
    assert_eq!(read(&b, "f.txt"), "from B local\n");
    assert_eq!(code(&b, "f.txt"), "M");

    // Skipping the snapshot still resolves.
    write(&a, "f.txt", "from A again\n");
    svn(&["commit", "-m", "A edits again"], Path::new(&a));
    let (_, none_id) = protect::resolve_with(&fx.env, &b, &s(&["f.txt"]), "working", trash, true).await.unwrap();
    assert!(none_id.is_none());
}

// 4 ------------------------------------------------------------------------------------

#[tokio::test]
async fn files_changed_later_are_kept_or_overwritten_after_saving_them() {
    if !tools_available() {
        return;
    }
    let fx = Fixture::new();
    let wc = fx.seeded("wc", &[("a.txt", "a1\n"), ("b.txt", "b1\n")]);
    write(&wc, "a.txt", "a2 at revert time\n");
    write(&wc, "b.txt", "b2 at revert time\n");
    let id = protect::revert(&fx.env, &wc, &s(&["a.txt", "b.txt"]), false).await.unwrap().unwrap();
    write(&wc, "a.txt", "a3 edited after\nmore\n");

    let list = query::list(&fx.env, &wc);
    assert_eq!(list[0].changed_later_count, 1);
    let detail = query::detail(&fx.env, &wc, &id).await.unwrap();
    let a = detail.files.iter().find(|f| f.path == "a.txt").unwrap();
    assert!(a.changed_later);
    assert!(a.changed_at.is_some_and(|t| t > 1_600_000_000_000));
    assert_eq!(a.current_stats.as_ref().map(|c| (c.added, c.removed)), Some((2, 1)));
    let b = detail.files.iter().find(|f| f.path == "b.txt").unwrap();
    assert!(!b.changed_later && b.changed_at.is_none());

    // Default: keep.
    let kept = restore::restore(&fx.env, &wc, &id, &[], &HashMap::new(), None).await.unwrap();
    assert_eq!((kept.restored, kept.kept), (1, 1), "{kept:?}");
    assert!(kept.new_snapshot_id.is_none());
    assert_eq!(read(&wc, "a.txt"), "a3 edited after\nmore\n");
    assert_eq!(read(&wc, "b.txt"), "b2 at revert time\n");

    // Overwrite: the current content is saved first.
    let mut choices = HashMap::new();
    choices.insert("a.txt".to_string(), "overwrite".to_string());
    let done = restore::restore(&fx.env, &wc, &id, &s(&["a.txt"]), &choices, None).await.unwrap();
    assert_eq!((done.restored, done.kept), (1, 0), "{done:?}");
    assert_eq!(read(&wc, "a.txt"), "a2 at revert time\n");
    let new_id = done.new_snapshot_id.expect("a new snapshot");
    let (new_dir, saved) = load(&fx.env.config_dir, &wc, &new_id).unwrap();
    assert_eq!(saved.kind, "restore");
    let index = saved.files.iter().find(|f| f.path == "a.txt").unwrap().index.unwrap();
    assert_eq!(std::fs::read_to_string(new_dir.join("files").join(index.to_string())).unwrap(), "a3 edited after\nmore\n");
    assert_eq!(query::list(&fx.env, &wc).len(), 2);

    // The "current" preview: snapshot against what is on disk now.
    let now = query::preview(&fx.env, &wc, &id, "b.txt", "current").await.unwrap();
    assert!(now.hunks.is_empty() && now.added == 0 && now.removed == 0);
    let then = query::preview(&fx.env, &wc, &id, "b.txt", "then").await.unwrap();
    assert_eq!((then.added, then.removed), (1, 1));
}

// 5 ------------------------------------------------------------------------------------

#[tokio::test]
async fn undo_update_goes_back_to_the_old_revision_with_local_changes() {
    if !tools_available() {
        return;
    }
    let fx = Fixture::new();
    let a = fx.seeded("a", &[("f.txt", "f1\n"), ("other.txt", "o1\n"), ("g.txt", "g1\n")]);
    let b = fx.checkout("b");
    write(&b, "f.txt", "f1 local\n");
    write(&a, "other.txt", "o2 from server\n");
    svn(&["commit", "-m", "A edits other"], Path::new(&a));

    let (result, id) = protect::update(&fx.env, &b, None, &none(), None, |_| {}, false).await.unwrap();
    let id = id.expect("update snapshot");
    assert_eq!(result.revision, 2);
    assert_eq!(read(&b, "other.txt"), "o2 from server\n");
    let list = query::list(&fx.env, &b);
    assert_eq!((list[0].title.as_str(), list[0].undoable), ("更新到 r2", true));
    let info = list[0].update.clone().unwrap();
    assert_eq!((info.from_rev, info.to_rev, info.local_changed), (1, 2, 1));

    let undone = restore::undo_update(&fx.env, &b, &id, &none(), None, |_| {}).await.unwrap();
    assert_eq!(undone.revision, 1);
    assert_eq!((undone.restored, undone.failed), (1, 0), "{undone:?}");
    assert_eq!(read(&b, "other.txt"), "o1\n");
    assert_eq!(read(&b, "f.txt"), "f1 local\n");
    assert_eq!(code(&b, "f.txt"), "M");
    assert_eq!(ops::info(&b).await.unwrap().revision, 1);
    // Done once.
    assert!(matches!(
        restore::undo_update(&fx.env, &b, &id, &none(), None, |_| {}).await,
        Err(SvnError::Refused(_))
    ));
    assert!(!query::list(&fx.env, &b)[0].undoable);
}

#[tokio::test]
async fn undo_update_is_refused_with_open_conflicts_and_only_for_the_newest_update() {
    if !tools_available() {
        return;
    }
    let fx = Fixture::new();
    let a = fx.seeded("a", &[("f.txt", "f1\n"), ("g.txt", "g1\n")]);
    let b = fx.checkout("b");
    write(&a, "f.txt", "f2 server\n");
    svn(&["commit", "-m", "r2"], Path::new(&a));
    write(&b, "f.txt", "f1 local\n");
    let (result, id) = protect::update(&fx.env, &b, None, &none(), None, |_| {}, false).await.unwrap();
    assert_eq!(result.conflicts.len(), 1);
    let id = id.unwrap();
    match restore::undo_update(&fx.env, &b, &id, &none(), None, |_| {}).await {
        Err(SvnError::HasConflicts(message)) => assert!(message.contains("冲突")),
        other => panic!("expected HasConflicts, got {other:?}"),
    }
    assert_eq!(ops::info(&b).await.unwrap().revision, 2);
    let error = crate::svn::error::CommandError::from(SvnError::HasConflicts("x".into()));
    assert_eq!(serde_json::to_value(&error).unwrap()["kind"], "has_conflicts");

    // Solve it, update again: only the newer update snapshot can be undone.
    svn(&["resolve", "--accept", "working", "f.txt"], Path::new(&b));
    write(&a, "g.txt", "g2 server\n");
    svn(&["commit", "-m", "r3"], Path::new(&a));
    let (_, second) = protect::update(&fx.env, &b, None, &none(), None, |_| {}, false).await.unwrap();
    let second = second.unwrap();
    assert!(matches!(
        restore::undo_update(&fx.env, &b, &id, &none(), None, |_| {}).await,
        Err(SvnError::Refused(_))
    ));
    let flags: Vec<(String, bool)> = query::list(&fx.env, &b).into_iter().map(|x| (x.id, x.undoable)).collect();
    assert_eq!(flags, vec![(second.clone(), true), (id, false)]);
    let done = restore::undo_update(&fx.env, &b, &second, &none(), None, |_| {}).await.unwrap();
    assert_eq!(done.revision, 2);
}

#[tokio::test]
async fn an_update_that_changes_nothing_leaves_no_snapshot() {
    if !tools_available() {
        return;
    }
    let fx = Fixture::new();
    let wc = fx.seeded("wc", &[("f.txt", "f1\n")]);
    write(&wc, "f.txt", "local\n");
    let (result, id) = protect::update(&fx.env, &wc, None, &none(), None, |_| {}, false).await.unwrap();
    assert_eq!(result.changed, 0);
    assert!(id.is_none());
    assert!(query::list(&fx.env, &wc).is_empty());
}

// 6 ------------------------------------------------------------------------------------

#[tokio::test]
async fn a_snapshot_that_cannot_be_written_stops_the_operation_unless_skipped() {
    if !tools_available() {
        return;
    }
    let fx = Fixture::new();
    let wc = fx.seeded("wc", &[("a.txt", "a1\n")]);
    write(&wc, "a.txt", "a2 local\n");
    // A plain file where the snapshot directory should be.
    std::fs::create_dir_all(&fx.env.config_dir).unwrap();
    std::fs::write(root_dir(&fx.env.config_dir), "not a directory").unwrap();

    let error = protect::revert(&fx.env, &wc, &s(&["a.txt"]), false).await.unwrap_err();
    assert!(matches!(error, SvnError::SnapshotFailed(_)), "{error:?}");
    assert_eq!(read(&wc, "a.txt"), "a2 local\n");
    assert_eq!(code(&wc, "a.txt"), "M");
    let json = serde_json::to_value(crate::svn::error::CommandError::from(error)).unwrap();
    assert_eq!(json["kind"], "snapshot_failed");
    assert!(!json["message"].as_str().unwrap().is_empty());

    let skipped = protect::revert(&fx.env, &wc, &s(&["a.txt"]), true).await.unwrap();
    assert!(skipped.is_none());
    assert_eq!(read(&wc, "a.txt"), "a1\n");

    // The same for delete untracked and update.
    write(&wc, "x.log", "x\n");
    let remove = |p: &Path| std::fs::remove_file(p).map_err(|e| e.to_string());
    let denied = protect::delete_unversioned_with(&fx.env, &wc, &s(&["x.log"]), remove, false).await;
    assert!(matches!(denied, Err(SvnError::SnapshotFailed(_))));
    assert!(Path::new(&wc).join("x.log").exists());
    let denied = protect::update(&fx.env, &wc, None, &none(), None, |_| {}, false).await;
    assert!(matches!(denied, Err(SvnError::SnapshotFailed(_))));
}

// 7 ------------------------------------------------------------------------------------

async fn plain_snapshot(env: &Env, wc: &str, age_days: u64, bytes: u64) -> String {
    let planned = vec![Planned {
        path: "f.txt".into(),
        node: "file",
        status: "modified".into(),
        history: false,
        want_props: false,
        source: Some(Path::new(wc).join("f.txt")),
        mine: false,
        conflict_kind: None,
        changelist: None,
    }];
    let cap = capture::begin(env, wc, "revert", format!("还原 {age_days}"), planned).await.unwrap();
    let (dir, mut manifest) = (cap.dir.clone(), cap.manifest.clone());
    manifest.created_at = now_ms() - age_days * 24 * 3600 * 1000;
    manifest.bytes = bytes;
    write_manifest(&dir, &manifest).unwrap();
    manifest.id
}

#[tokio::test]
async fn cleanup_follows_retention_days_and_quota_and_keeps_the_newest() {
    if !tools_available() {
        return;
    }
    let fx = Fixture::new();
    let wc = fx.seeded("wc", &[("f.txt", "f1\n")]);
    write(&wc, "f.txt", "local\n");
    let dir = wc_dir(&fx.env.config_dir, &wc);
    let ids = [
        plain_snapshot(&fx.env, &wc, 20, 100).await,
        plain_snapshot(&fx.env, &wc, 10, 100).await,
        plain_snapshot(&fx.env, &wc, 3, 100).await,
        plain_snapshot(&fx.env, &wc, 0, 100).await,
    ];
    let remaining = || manifests_in(&dir).into_iter().map(|(_, m)| m.id).collect::<Vec<_>>();
    assert_eq!(remaining().len(), 4);

    // Retention: older than 14 days goes.
    let report = cleanup_wc_dir(&dir, 14, u64::MAX, now_ms());
    assert_eq!(report.removed, 1);
    assert_eq!(remaining(), vec![ids[3].clone(), ids[2].clone(), ids[1].clone()]);

    // Quota 250: the two newest fit (200), the third would make 300.
    let report = cleanup_wc_dir(&dir, 14, 250, now_ms());
    assert_eq!((report.removed, report.freed_bytes), (1, 100));
    assert_eq!(remaining(), vec![ids[3].clone(), ids[2].clone()]);

    // A quota smaller than one snapshot still keeps the newest.
    cleanup_wc_dir(&dir, 14, 10, now_ms());
    assert_eq!(remaining(), vec![ids[3].clone()]);
    assert!(dir.join(&ids[3]).join("manifest.json").is_file());

    // The usage and clear-all views.
    let usage = usage(&fx.env.config_dir);
    assert_eq!((usage.total_count, usage.total_bytes), (1, 100));
    assert_eq!(usage.workspaces[0].path, wc);
    let cleared = clear_all(&fx.env.config_dir).unwrap();
    assert_eq!(cleared.removed, 1);
    assert_eq!(super::usage(&fx.env.config_dir).total_count, 0);
}

#[tokio::test]
async fn a_new_snapshot_triggers_cleanup_with_the_settings() {
    if !tools_available() {
        return;
    }
    let fx = Fixture::new();
    let wc = fx.seeded("wc", &[("f.txt", "f1\n")]);
    write(&wc, "f.txt", "local\n");
    let old = plain_snapshot(&fx.env, &wc, 40, 10).await;
    let id = protect::revert(&fx.env, &wc, &s(&["f.txt"]), false).await.unwrap().unwrap();
    let ids: Vec<String> = query::list(&fx.env, &wc).into_iter().map(|x| x.id).collect();
    assert_eq!(ids, vec![id]);
    assert!(!ids.contains(&old));
}

// 8 ------------------------------------------------------------------------------------

#[tokio::test]
async fn directory_property_changes_are_restored() {
    if !tools_available() {
        return;
    }
    let fx = Fixture::new();
    let wc = fx.seeded("wc", &[("f.txt", "f1\n")]);
    svn(&["propset", "svn:ignore", "build", "."], Path::new(&wc));
    svn(&["commit", "-m", "ignore"], Path::new(&wc));
    svn(&["update"], Path::new(&wc));
    svn(&["propset", "svn:ignore", "build\ndist", "."], Path::new(&wc));
    svn(&["propset", "team:note", "hello world", "."], Path::new(&wc));

    let id = protect::revert(&fx.env, &wc, &s(&["."]), false).await.unwrap().expect("snapshot for props");
    assert_eq!(svn(&["propget", "svn:ignore", "."], Path::new(&wc)).trim(), "build");
    assert!(svn(&["proplist", "."], Path::new(&wc)).contains("svn:ignore"));
    assert!(!svn(&["proplist", "."], Path::new(&wc)).contains("team:note"));

    // A property that is there now but not in the snapshot goes away on restore.
    svn(&["propset", "extra", "1", "."], Path::new(&wc));
    let preview = query::preview(&fx.env, &wc, &id, ".", "then").await.unwrap();
    let names: Vec<(&str, &str)> = preview.props.iter().map(|p| (p.name.as_str(), p.action)).collect();
    assert_eq!(names, vec![("svn:ignore", "modified"), ("team:note", "added")]);

    let result = restore::restore(&fx.env, &wc, &id, &[], &HashMap::new(), None).await.unwrap();
    assert_eq!((result.restored, result.failed), (1, 0), "{result:?}");
    assert_eq!(svn(&["propget", "svn:ignore", "."], Path::new(&wc)).trim(), "build\ndist");
    assert_eq!(svn(&["propget", "team:note", "."], Path::new(&wc)).trim(), "hello world");
    assert!(!svn(&["proplist", "."], Path::new(&wc)).contains("extra"));
}

#[test]
fn proplist_xml_is_parsed_including_base64_and_empty_values() {
    let xml = r#"<?xml version="1.0"?><properties><target path="."><property name="svn:ignore">build
dist</property><property name="empty"/><property name="enc" encoding="base64">aGk6IOS4reaWhw==</property><property name="amp">a &amp; b</property></target></properties>"#;
    let props = capture::parse_proplist(xml).unwrap();
    assert_eq!(props["svn:ignore"], "build\ndist");
    assert_eq!(props["empty"], "");
    assert_eq!(props["enc"], "hi: 中文");
    assert_eq!(props["amp"], "a & b");
}

#[test]
fn text_diff_numbers_lines_like_svn() {
    let d = query::text_diff("f.txt", "a\nb\nc\nd\ne\nf\ng\nh\n", "a\nb\nc\nX\ne\nf\ng\nh\ni\n");
    assert_eq!((d.added, d.removed), (2, 1));
    assert_eq!(d.hunks.len(), 1);
    let h = &d.hunks[0];
    assert_eq!(h.header, "@@ -1,8 +1,9 @@");
    let del = h.lines.iter().find(|l| l.kind == "del").unwrap();
    assert_eq!((del.old_no, del.new_no, del.text.as_str()), (Some(4), None, "d"));
    let add = h.lines.iter().find(|l| l.text == "i").unwrap();
    assert_eq!((add.old_no, add.new_no), (None, Some(9)));
    let new_file = query::text_diff("n.txt", "", "one\ntwo\n");
    assert_eq!(new_file.hunks[0].header, "@@ -0,0 +1,2 @@");
    assert!(query::text_diff("e.txt", "same\n", "same\n").hunks.is_empty());
}

#[tokio::test]
async fn status_gives_size_for_untracked_and_added_files_only() {
    if !tools_available() {
        return;
    }
    let fx = Fixture::new();
    let wc = fx.seeded("wc", &[("a.txt", "a1\n")]);
    write(&wc, "new.txt", "12345");
    write(&wc, "added.txt", "abc");
    svn(&["add", "added.txt"], Path::new(&wc));
    write(&wc, "a.txt", "changed\n");
    std::fs::create_dir(Path::new(&wc).join("dir")).unwrap();
    write(&wc, "dir/x.txt", "x");
    let list = ops::status(&wc).await.unwrap();
    let size = |p: &str| list.iter().find(|e| e.path == p).unwrap_or_else(|| panic!("{p}: {list:?}")).size;
    assert_eq!(size("new.txt"), Some(5));
    assert_eq!(size("added.txt"), Some(3));
    assert_eq!(size("a.txt"), None);
    assert_eq!(size("dir"), None);
}
