// Revert commits, restore to a revision, compare, update to a revision (stay note) and relocate,
// against throw-away file:// repositories. Skipped when svn / svnadmin are not installed.

use std::path::Path;

use super::error::{CommandError, ErrorKind};
use super::executor::SvnError;
use super::operations as ops;
use super::rev_ops::{self as rv, Side};
use super::{pins, relocate, store};
use crate::commands;
use crate::rpc::Ctx;
use crate::snapshot::branch_ops;
use crate::snapshot::query;
use crate::snapshot::rev_ops as snap;
use crate::snapshot::tests::{none, read, svn, tools_available, write, Fixture};

fn kind_of(error: SvnError) -> ErrorKind {
    CommandError::from(error).kind
}

fn commit(wc: &str, message: &str) {
    svn(&["commit", "-m", message], Path::new(wc));
}

fn update(wc: &str) {
    svn(&["update"], Path::new(wc));
}

const A0: &str = "l1\nl2\nl3\nl4\nl5\nl6\n";

/// r1: a.txt, b.txt, dir/d.txt   r2: a.txt l2 -> L2   r3: b.txt gets a line
/// r4: a.txt l5 -> L5, c.txt added. The working copy is updated to r4.
fn base() -> (Fixture, String) {
    let fx = Fixture::new();
    let wc = fx.checkout("w");
    write(&wc, "a.txt", A0);
    write(&wc, "b.txt", "b1\n");
    std::fs::create_dir(Path::new(&wc).join("dir")).unwrap();
    write(&wc, "dir/d.txt", "d1\n");
    svn(&["add", "a.txt", "b.txt", "dir"], Path::new(&wc));
    commit(&wc, "初始文件");
    write(&wc, "a.txt", "l1\nL2\nl3\nl4\nl5\nl6\n");
    commit(&wc, "改第二行");
    write(&wc, "b.txt", "b1\nb2\n");
    commit(&wc, "b 加一行");
    write(&wc, "a.txt", "l1\nL2\nl3\nl4\nL5\nl6\n");
    write(&wc, "c.txt", "c1\n");
    svn(&["add", "c.txt"], Path::new(&wc));
    commit(&wc, "改第五行并新增 c");
    update(&wc);
    (fx, wc)
}

#[tokio::test]
async fn revert_one_commit_then_go_back() {
    if !tools_available() {
        return;
    }
    let (fx, wc) = base();
    let check = rv::revert_precheck(&wc, &[3], &none()).await.unwrap();
    assert!(check.can_revert, "{check:?}");
    assert_eq!((check.wc_revision, check.revisions[0].summary.as_str()), (4, "b 加一行"));

    let preview = rv::revert_preview(&wc, &[3], &none()).await.unwrap();
    assert!(preview.files.iter().any(|f| f.path == "b.txt" && f.status == "U"), "{preview:?}");
    assert_eq!(read(&wc, "b.txt"), "b1\nb2\n", "preview must not touch the working copy");
    assert!(ops::status(&wc).await.unwrap().is_empty());

    let done = snap::revert_commits(&fx.env, &wc, &[3], &none(), None, |_| {}).await.unwrap();
    assert_eq!(read(&wc, "b.txt"), "b1\n");
    assert_eq!(done.suggested_message, "撤销 r3：b 加一行");
    assert!(done.parsed.files.iter().all(|f| !f.conflict));
    let id = done.snapshot_id.unwrap();
    let (_, manifest) = crate::snapshot::load(&fx.env.config_dir, &wc, &id).unwrap();
    assert_eq!(manifest.kind, "revert_commit");
    assert_eq!(manifest.merge.unwrap().revs, vec![3]);
    let summary = query::list(&fx.env, &wc).into_iter().find(|s| s.id == id).unwrap();
    assert!(summary.undoable);

    // The result is an ordinary local change; going back restores the clean state.
    let status = ops::status(&wc).await.unwrap();
    assert!(status.iter().any(|e| e.path == "b.txt" && e.status_code == "modified"));
    let undo = branch_ops::merge_undo(&fx.env, &wc, &id).await.unwrap();
    assert!(undo.clean, "{undo:?}");
    assert_eq!(read(&wc, "b.txt"), "b1\nb2\n");
    assert!(ops::status(&wc).await.unwrap().is_empty());
}

#[tokio::test]
async fn revert_two_separate_commits_at_once() {
    if !tools_available() {
        return;
    }
    let (fx, wc) = base();
    let done = snap::revert_commits(&fx.env, &wc, &[2, 4], &none(), None, |_| {}).await.unwrap();
    assert_eq!(read(&wc, "a.txt"), A0);
    assert!(!Path::new(&wc).join("c.txt").exists(), "the file r4 added is gone");
    assert_eq!(read(&wc, "b.txt"), "b1\nb2\n", "r3 stays");
    assert_eq!(done.suggested_message, "撤销 r4、r2\n\nr4 改第五行并新增 c\nr2 改第二行");
    let status = ops::status(&wc).await.unwrap();
    assert!(status.iter().any(|e| e.path == "c.txt" && e.status_code == "deleted"), "{status:?}");
    let undo = branch_ops::merge_undo(&fx.env, &wc, done.snapshot_id.as_deref().unwrap()).await.unwrap();
    assert!(undo.clean);
    assert!(Path::new(&wc).join("c.txt").exists());
    assert_eq!(read(&wc, "a.txt"), "l1\nL2\nl3\nl4\nL5\nl6\n");
}

#[tokio::test]
async fn revert_conflicts_are_reported_and_the_snapshot_still_goes_back() {
    if !tools_available() {
        return;
    }
    let (fx, wc) = base();
    write(&wc, "a.txt", "l1\nX2\nl3\nl4\nL5\nl6\n");
    commit(&wc, "第二行又改了");
    update(&wc);
    let preview = rv::revert_preview(&wc, &[2], &none()).await.unwrap();
    assert!(preview.files.iter().any(|f| f.path == "a.txt" && f.conflict), "{preview:?}");
    let done = snap::revert_commits(&fx.env, &wc, &[2], &none(), None, |_| {}).await.unwrap();
    assert!(done.parsed.files.iter().any(|f| f.path == "a.txt" && f.conflict));
    assert!(ops::status(&wc).await.unwrap().iter().any(|e| e.path == "a.txt" && e.conflict_kind.is_some()));
    let undo = branch_ops::merge_undo(&fx.env, &wc, done.snapshot_id.as_deref().unwrap()).await.unwrap();
    assert!(undo.clean, "{undo:?}");
    assert_eq!(read(&wc, "a.txt"), "l1\nX2\nl3\nl4\nL5\nl6\n");
}

#[tokio::test]
async fn revert_refuses_revisions_not_in_the_working_copy_local_changes_and_mixed_revisions() {
    if !tools_available() {
        return;
    }
    let (fx, wc) = base();
    let other = fx.checkout("w2");
    write(&wc, "b.txt", "b1\nb2\nb3\n");
    commit(&wc, "r5");
    // `other` still is at r4.
    let check = rv::revert_precheck(&other, &[5, 3], &none()).await.unwrap();
    assert_eq!(check.not_updated, vec![5]);
    assert!(!check.can_revert);
    assert_eq!(check.blocked_kind.as_deref(), Some("not_in_working_copy"));
    assert!(check.blocked_reason.unwrap().contains("r5"));
    let e = snap::revert_commits(&fx.env, &other, &[5], &none(), None, |_| {}).await.unwrap_err();
    assert_eq!(kind_of(e.error), ErrorKind::NotInWorkingCopy);
    assert!(e.snapshot_id.is_none());
    assert_eq!(
        CommandError::from(rv::revert_preview(&other, &[5], &none()).await.unwrap_err()).kind,
        ErrorKind::NotInWorkingCopy
    );
    assert!(query::list(&fx.env, &other).is_empty(), "a refused revert leaves no snapshot");

    // Local changes.
    write(&other, "a.txt", "local\n");
    let e = snap::revert_commits(&fx.env, &other, &[3], &none(), None, |_| {}).await.unwrap_err();
    assert_eq!(kind_of(e.error), ErrorKind::NotClean);
    svn(&["revert", "a.txt"], Path::new(&other));

    // Mixed revisions: `wc` just committed r5 on one file only.
    let e = snap::revert_commits(&fx.env, &wc, &[3], &none(), None, |_| {}).await.unwrap_err();
    assert_eq!(kind_of(e.error), ErrorKind::MixedRevisions);
    update(&wc);
    snap::revert_commits(&fx.env, &wc, &[3], &none(), None, |_| {}).await.unwrap();
}

#[tokio::test]
async fn a_commit_that_only_creates_a_branch_cannot_be_reverted() {
    if !tools_available() {
        return;
    }
    let (fx, wc) = base();
    svn(&["copy", &format!("{}/dir", fx.url), &format!("{}/dir-copy", fx.url), "-m", "复制目录"], &fx.root);
    update(&wc);
    let check = rv::revert_precheck(&wc, &[5], &none()).await.unwrap();
    assert_eq!(check.branch_creation, vec![5]);
    assert_eq!(check.blocked_kind.as_deref(), Some("refused"));
    let e = snap::revert_commits(&fx.env, &wc, &[5], &none(), None, |_| {}).await.unwrap_err();
    assert_eq!(kind_of(e.error), ErrorKind::Other);
}

// ---- restore -------------------------------------------------------------------------

#[tokio::test]
async fn restore_a_file_keeps_local_changes_in_the_snapshot() {
    if !tools_available() {
        return;
    }
    let (fx, wc) = base();
    write(&wc, "b.txt", "local\n");
    let options = rv::restore_options(&wc, "b.txt", 1, &none()).await.unwrap();
    assert_eq!((options.kind.as_str(), options.node_kind.as_str()), ("normal", "file"));
    assert!(options.has_local_changes && options.exists_now);

    let done = snap::restore_to_revision(&fx.env, &wc, "b.txt", 1, "", &none(), None, |_| {}).await.unwrap();
    assert_eq!(read(&wc, "b.txt"), "b1\n");
    assert_eq!(done.action.dest(), "b.txt");
    let status = ops::status(&wc).await.unwrap();
    assert!(status.iter().any(|e| e.path == "b.txt" && e.status_code == "modified"), "r1 differs from r3 (BASE)");
    let id = done.snapshot_id.unwrap();
    let (_, manifest) = crate::snapshot::load(&fx.env.config_dir, &wc, &id).unwrap();
    assert_eq!(manifest.kind, "restore_rev");
    assert_eq!(manifest.files.len(), 1, "the overwritten local content is stored");

    let undo = snap::restore_undo(&fx.env, &wc, &id).await.unwrap();
    assert!(undo.failed.is_empty(), "{undo:?}");
    assert_eq!(read(&wc, "b.txt"), "local\n");
    assert!(snap::restore_undo(&fx.env, &wc, &id).await.is_err(), "only once");
}

#[tokio::test]
async fn restore_a_renamed_file_into_the_new_name_or_back_under_the_old_one() {
    if !tools_available() {
        return;
    }
    let (fx, wc) = base();
    svn(&["move", "a.txt", "home.txt"], Path::new(&wc));
    commit(&wc, "a 改名为 home");
    update(&wc);
    let options = rv::restore_options(&wc, "a.txt", 2, &none()).await.unwrap();
    assert_eq!(options.kind, "renamed");
    assert_eq!(options.current_path.as_deref(), Some("home.txt"));
    assert_eq!(options.changed_rev, Some(5));
    assert_eq!(options.changed_message.as_deref(), Some("a 改名为 home"));

    // Mode current: the content of r2 goes into home.txt.
    let done = snap::restore_to_revision(&fx.env, &wc, "a.txt", 2, "current", &none(), None, |_| {}).await.unwrap();
    assert_eq!(done.action.dest(), "home.txt");
    assert_eq!(read(&wc, "home.txt"), "l1\nL2\nl3\nl4\nl5\nl6\n");
    assert!(!Path::new(&wc).join("a.txt").exists());
    let undo = snap::restore_undo(&fx.env, &wc, done.snapshot_id.as_deref().unwrap()).await.unwrap();
    assert!(undo.failed.is_empty());
    assert_eq!(read(&wc, "home.txt"), "l1\nL2\nl3\nl4\nL5\nl6\n");
    assert!(ops::status(&wc).await.unwrap().is_empty());

    // Mode original: a.txt comes back with its history, home.txt stays.
    let done = snap::restore_to_revision(&fx.env, &wc, "a.txt", 2, "original", &none(), None, |_| {}).await.unwrap();
    assert_eq!(done.action.dest(), "a.txt");
    assert_eq!(read(&wc, "a.txt"), "l1\nL2\nl3\nl4\nl5\nl6\n");
    assert_eq!(read(&wc, "home.txt"), "l1\nL2\nl3\nl4\nL5\nl6\n");
    let log = svn(&["log", "-q", "a.txt"], Path::new(&wc));
    assert!(log.contains("r2 ") && log.contains("r1 "), "history is kept: {log}");
    let id = done.snapshot_id.unwrap();
    snap::restore_undo(&fx.env, &wc, &id).await.unwrap();
    assert!(!Path::new(&wc).join("a.txt").exists());
    assert!(ops::status(&wc).await.unwrap().is_empty());
}

#[tokio::test]
async fn restore_a_deleted_file_adds_it_back_with_history_unless_the_place_is_taken() {
    if !tools_available() {
        return;
    }
    let (fx, wc) = base();
    svn(&["delete", "dir/d.txt"], Path::new(&wc));
    commit(&wc, "删除 d");
    update(&wc);
    let options = rv::restore_options(&wc, "dir/d.txt", 1, &none()).await.unwrap();
    assert_eq!(options.kind, "deleted");
    assert_eq!(options.changed_rev, Some(5));
    assert!(!options.exists_now);

    write(&wc, "dir/d.txt", "taken\n");
    let e = snap::restore_to_revision(&fx.env, &wc, "dir/d.txt", 1, "", &none(), None, |_| {}).await.unwrap_err();
    assert_eq!(kind_of(e.error), ErrorKind::TargetExists);
    std::fs::remove_file(Path::new(&wc).join("dir/d.txt")).unwrap();

    let done = snap::restore_to_revision(&fx.env, &wc, "dir/d.txt", 1, "", &none(), None, |_| {}).await.unwrap();
    assert_eq!(read(&wc, "dir/d.txt"), "d1\n");
    assert!(svn(&["log", "-q", "dir/d.txt"], Path::new(&wc)).contains("r1 "));
    let status = ops::status(&wc).await.unwrap();
    assert!(status.iter().any(|e| e.path == "dir/d.txt" && e.status_code == "added" && e.history), "{status:?}");
    snap::restore_undo(&fx.env, &wc, done.snapshot_id.as_deref().unwrap()).await.unwrap();
    assert!(!Path::new(&wc).join("dir/d.txt").exists());
    assert!(ops::status(&wc).await.unwrap().is_empty());

    // Something that did not exist yet.
    let e = rv::plan_restore(&wc, "c.txt", 1, "", &none()).await.unwrap_err();
    assert_eq!(kind_of(e), ErrorKind::NotFound);
}

#[tokio::test]
async fn restore_a_directory_as_a_whole_needs_it_clean() {
    if !tools_available() {
        return;
    }
    let fx = Fixture::new();
    let wc = fx.checkout("w");
    std::fs::create_dir(Path::new(&wc).join("dir")).unwrap();
    write(&wc, "dir/d.txt", "d1\n");
    write(&wc, "dir/e.txt", "e1\n");
    svn(&["add", "dir"], Path::new(&wc));
    commit(&wc, "目录");
    write(&wc, "dir/d.txt", "d2\n");
    write(&wc, "dir/f.txt", "f1\n");
    svn(&["add", "dir/f.txt"], Path::new(&wc));
    svn(&["delete", "dir/e.txt"], Path::new(&wc));
    commit(&wc, "改 d、删 e、加 f");
    update(&wc);

    write(&wc, "dir/d.txt", "dirty\n");
    let e = snap::restore_to_revision(&fx.env, &wc, "dir", 1, "", &none(), None, |_| {}).await.unwrap_err();
    assert_eq!(kind_of(e.error), ErrorKind::NotClean);
    svn(&["revert", "dir/d.txt"], Path::new(&wc));

    let done = snap::restore_to_revision(&fx.env, &wc, "dir", 1, "", &none(), None, |_| {}).await.unwrap();
    assert_eq!(read(&wc, "dir/d.txt"), "d1\n");
    assert_eq!(read(&wc, "dir/e.txt"), "e1\n");
    assert!(!Path::new(&wc).join("dir/f.txt").exists());
    assert!(done.run.conflicts.is_empty());
    assert!(done.action.command(1).starts_with("svn merge -r 2:1 "), "{}", done.action.command(1));
    let id = done.snapshot_id.unwrap();
    let undo = snap::restore_undo(&fx.env, &wc, &id).await.unwrap();
    assert!(undo.failed.is_empty(), "{undo:?}");
    assert_eq!(read(&wc, "dir/d.txt"), "d2\n");
    assert!(Path::new(&wc).join("dir/f.txt").exists());
    assert!(!Path::new(&wc).join("dir/e.txt").exists());
    assert!(ops::status(&wc).await.unwrap().is_empty(), "{:?}", ops::status(&wc).await.unwrap());
}

// ---- compare -------------------------------------------------------------------------

#[tokio::test]
async fn compare_two_revisions_with_properties_and_with_the_working_copy() {
    if !tools_available() {
        return;
    }
    let (_fx, wc) = base();
    svn(&["propset", "team:owner", "ops", "dir"], Path::new(&wc));
    commit(&wc, "目录加属性");
    update(&wc);

    let result = rv::compare(&wc, None, 1, Side::Revision(4), &none()).await.unwrap();
    let item = |path: &str| result.files.iter().find(|f| f.path == path).map(|f| (f.item.as_str(), f.props.as_str()));
    assert_eq!(item("a.txt"), Some(("modified", "none")));
    assert_eq!(item("b.txt"), Some(("modified", "none")));
    assert_eq!(item("c.txt"), Some(("added", "none")));
    assert_eq!(item("dir/d.txt"), None);

    let props = rv::compare(&wc, None, 4, Side::Revision(5), &none()).await.unwrap();
    assert_eq!(props.files.len(), 1, "{props:?}");
    assert_eq!((props.files[0].path.as_str(), props.files[0].item.as_str(), props.files[0].props.as_str()), ("dir", "none", "modified"));

    // A sub path: names are relative to it.
    let sub = rv::compare(&wc, Some("dir"), 4, Side::Revision(5), &none()).await.unwrap();
    assert_eq!(sub.files[0].path, ".");

    // The working copy side, with a local change on top of BASE.
    write(&wc, "b.txt", "b1\nlocal\n");
    let working = rv::compare(&wc, None, 1, Side::Working, &none()).await.unwrap();
    let b = working.files.iter().find(|f| f.path == "b.txt").unwrap();
    assert!(b.local_change && !b.conflicted);
    assert!(!working.files.iter().find(|f| f.path == "a.txt").unwrap().local_change);
    assert_eq!(working.rev_b, None);

    let file = rv::compare_file(&wc, "a.txt", 1, Side::Revision(4), &none()).await.unwrap();
    assert_eq!((file.path.as_str(), file.added, file.removed), ("a.txt", 2, 2));
    let file = rv::compare_file(&wc, "b.txt", 1, Side::Working, &none()).await.unwrap();
    assert_eq!((file.added, file.removed), (1, 0));
    assert!(file.hunks[0].lines.iter().any(|l| l.text.contains("local")));
}

#[tokio::test]
async fn compare_the_working_copy_refuses_a_conflicted_file() {
    if !tools_available() {
        return;
    }
    let (_fx, wc) = base();
    // Make a conflict on b.txt: a local change against a newer commit from another checkout.
    let other = _fx.checkout("w2");
    write(&other, "b.txt", "other\n");
    commit(&other, "另一处改 b");
    write(&wc, "b.txt", "mine\n");
    svn(&["update", "--accept", "postpone"], Path::new(&wc));
    let working = rv::compare(&wc, None, 1, Side::Working, &none()).await.unwrap();
    assert!(working.files.iter().find(|f| f.path == "b.txt").unwrap().conflicted);
    let e = rv::compare_file(&wc, "b.txt", 1, Side::Working, &none()).await.unwrap_err();
    assert_eq!(kind_of(e), ErrorKind::HasConflicts);
}

// ---- update to a revision / the stay note -------------------------------------------------

#[tokio::test]
async fn update_to_a_revision_is_remembered_until_the_next_update() {
    if !tools_available() {
        return;
    }
    let (fx, wc) = base();
    let (ctx, _rx) = Ctx::for_test(fx.env.config_dir.clone());
    let info = commands::svn_info(&ctx, wc.clone()).await.unwrap();
    assert_eq!((info.revision, info.pinned_revision), (4, None));
    assert!(!info.uuid.is_empty());

    let done = commands::svn_update(&ctx, wc.clone(), None, false, Some(2)).await.unwrap();
    assert_eq!((done.value.result.revision, done.value.pinned_revision), (2, Some(2)));
    assert_eq!(read(&wc, "a.txt"), "l1\nL2\nl3\nl4\nl5\nl6\n");
    let info = commands::svn_info(&ctx, wc.clone()).await.unwrap();
    assert_eq!((info.revision, info.pinned_revision), (2, Some(2)));
    assert_eq!(pins::get(&fx.env.config_dir, &wc), Some(2), "kept on disk for a restart");
    // The snapshot of that update undoes it (back to r4), which also forgets the note.
    let id = done.snapshot_id.unwrap();
    let (ctx2, _rx2) = Ctx::for_test(fx.env.config_dir.clone());
    commands::snapshot_undo_update(&ctx2, wc.clone(), id, None).await.unwrap();
    assert_eq!(commands::svn_info(&ctx2, wc.clone()).await.unwrap().pinned_revision, None);

    // Back to an older revision, then "back to the latest".
    commands::svn_update(&ctx, wc.clone(), None, true, Some(3)).await.unwrap();
    assert_eq!(commands::svn_info(&ctx, wc.clone()).await.unwrap().pinned_revision, Some(3));
    let count = commands::svn_incoming_count(&ctx, wc.clone(), None).await.unwrap();
    assert_eq!((count.base, count.head), (3, 4));
    assert_eq!(pins::get(&fx.env.config_dir, &wc), Some(3), "still behind: the note stays");
    let latest = commands::svn_update(&ctx, wc.clone(), None, true, None).await.unwrap();
    assert_eq!((latest.value.result.revision, latest.value.pinned_revision), (4, None));
    assert_eq!(pins::get(&fx.env.config_dir, &wc), None);

    // Updating to the newest revision by number is not "staying" anywhere.
    commands::svn_update(&ctx, wc.clone(), None, true, Some(4)).await.unwrap();
    assert_eq!(pins::get(&fx.env.config_dir, &wc), None);

    // A note that no longer matches the working copy (updated by hand) is dropped.
    commands::svn_update(&ctx, wc.clone(), None, true, Some(2)).await.unwrap();
    update(&wc);
    assert_eq!(commands::svn_info(&ctx, wc.clone()).await.unwrap().pinned_revision, None);
    assert_eq!(pins::get(&fx.env.config_dir, &wc), None);
}

// ---- relocate ----------------------------------------------------------------------------

fn copy_repo(fx: &Fixture, name: &str) -> String {
    let from = fx.root.join("repo");
    let to = fx.root.join(name);
    let out = std::process::Command::new("cp").arg("-R").arg(&from).arg(&to).output().unwrap();
    assert!(out.status.success());
    format!("file://{}", to.to_str().unwrap())
}

#[tokio::test]
async fn relocate_to_the_same_repository_moves_the_chosen_working_copies_too() {
    if !tools_available() {
        return;
    }
    let (fx, wc) = base();
    let sibling = fx.checkout("w2");
    let third = fx.checkout("w3");
    let config = fx.env.config_dir.clone();
    for path in [&wc, &sibling] {
        store::add_workspace(&config, path).await.unwrap();
    }
    let new_url = copy_repo(&fx, "repo-moved");

    let check = relocate::check(&config, &wc, &new_url, &none()).await.unwrap();
    assert!(check.same_repository && check.path_matches && check.can_relocate, "{check:?}");
    assert_eq!(check.old_uuid, check.new_uuid);
    assert_eq!(check.others.len(), 1, "only registered working copies of the same server");
    assert_eq!(check.others[0].path, sibling);
    assert!(check.others[0].uuid_match);

    let done = relocate::relocate(&config, &wc, &new_url, &[sibling.clone(), third.clone()], &none()).await.unwrap();
    assert_eq!(ops::info(&wc).await.unwrap().url, new_url);
    assert_eq!(ops::info(&sibling).await.unwrap().url, new_url);
    assert!(done.outcomes[0].ok && done.outcomes[1].ok);
    assert!(!done.outcomes[2].ok, "a working copy that is not registered is not touched");
    assert_ne!(ops::info(&third).await.unwrap().url, new_url);
    // Nothing else changed: the working copy still works against the new address.
    write(&wc, "b.txt", "b1\nb2\nnew\n");
    commit(&wc, "在新地址提交");
    assert_eq!(ops::status(&wc).await.unwrap().len(), 0);
}

#[tokio::test]
async fn relocate_to_another_repository_is_refused() {
    if !tools_available() {
        return;
    }
    let (fx, wc) = base();
    let other_repo = fx.root.join("other-repo");
    assert!(std::process::Command::new("svnadmin").arg("create").arg(&other_repo).output().unwrap().status.success());
    let other_url = format!("file://{}", other_repo.to_str().unwrap());
    let before = ops::info(&wc).await.unwrap();

    let check = relocate::check(&fx.env.config_dir, &wc, &other_url, &none()).await.unwrap();
    assert!(!check.same_repository && !check.can_relocate);
    assert_ne!(check.old_uuid, check.new_uuid);
    let e = relocate::relocate(&fx.env.config_dir, &wc, &other_url, &[], &none()).await.unwrap_err();
    assert_eq!(kind_of(e), ErrorKind::UuidMismatch);
    assert_eq!(ops::info(&wc).await.unwrap().url, before.url);

    // Not an address at all.
    let e = relocate::check(&fx.env.config_dir, &wc, "不是地址", &none()).await.unwrap_err();
    assert_eq!(kind_of(e), ErrorKind::Other);
}

#[tokio::test]
async fn relocate_refuses_an_address_that_points_somewhere_else_in_the_repository() {
    if !tools_available() {
        return;
    }
    let (fx, wc) = base();
    let moved = copy_repo(&fx, "repo-moved");
    // The working copy is at the repository root; the new address points at a sub directory.
    let e = relocate::relocate(&fx.env.config_dir, &wc, &format!("{moved}/dir"), &[], &none()).await.unwrap_err();
    assert!(matches!(e, SvnError::InvalidArguments(_)), "{e:?}");
}
