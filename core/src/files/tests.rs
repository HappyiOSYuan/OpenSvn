// Tests for the "all files" operations against throw-away repositories (svnadmin create ->
// file:// checkout). Skipped when svn / svnadmin are not installed.

use std::path::Path;

use super::ignore::{self, Mode};
use super::list::{self, externals_dirs};
use super::locks;
use super::moves;
use super::props;
use crate::snapshot::restore;
use crate::snapshot::tests::{code, none, read, s, svn, tools_available, write, Fixture};
use crate::svn::error::{CommandError, ErrorKind};
use crate::svn::executor::SvnError;
use crate::svn::net::{Credentials, NetSession};
use crate::svn::operations as ops;

fn err(e: SvnError) -> CommandError {
    CommandError::from(e)
}

fn bob() -> NetSession {
    NetSession::from_credentials(Some(&Credentials { username: "bob".into(), password: String::new(), remember: false }))
}

fn propset_file(wc: &Path, name: &str, value: &str, target: &str) {
    let file = wc.join("../propvalue.tmp");
    std::fs::write(&file, value).unwrap();
    svn(&["propset", name, "-F", file.to_str().unwrap(), target], wc);
    std::fs::remove_file(file).unwrap();
}

fn item<'a>(items: &'a [list::DirItem], name: &str) -> &'a list::DirItem {
    items.iter().find(|i| i.name == name).unwrap_or_else(|| panic!("no {name} in {:?}", items.iter().map(|i| &i.name).collect::<Vec<_>>()))
}

// ---- listing ------------------------------------------------------------------

#[tokio::test]
async fn list_dir_reports_status_lock_props_moves_and_disk_state() {
    if !tools_available() {
        return;
    }
    let fx = Fixture::new();
    let wc = fx.seeded(
        "a",
        &[
            ("keep.txt", "keep\n"),
            ("old.txt", "old\n"),
            ("gone.txt", "gone\n"),
            ("removed.txt", "removed\n"),
            ("sheet.xlsx", "xlsx\n"),
            ("locked.txt", "locked\n"),
            ("sub/inner.txt", "inner\n"),
            ("libs/readme.txt", "libs\n"),
        ],
    );
    let root = Path::new(&wc);
    svn(&["propset", "svn:needs-lock", "*", "sheet.xlsx"], root);
    propset_file(root, "svn:externals", "-r 1 ^/sub vendor\n", "libs");
    svn(&["propset", "svn:ignore", "*.log", "."], root);
    svn(&["commit", "-m", "props"], root);
    svn(&["update"], root);
    svn(&["lock", "-m", "mine", "locked.txt"], root);
    svn(&["move", "old.txt", "new.txt"], root);
    svn(&["delete", "removed.txt"], root);
    std::fs::remove_file(root.join("gone.txt")).unwrap();
    write(&wc, "untracked.txt", "u\n");
    write(&wc, "build.log", "log\n");
    write(&wc, "keep.txt", "changed\n");

    let items = list::list_dir(&wc, "", false, None).await.unwrap();
    assert!(items.iter().all(|i| i.name != "build.log"), "ignored items are hidden by default");
    assert!(items.iter().all(|i| i.name != ".svn"));
    let keep = item(&items, "keep.txt");
    assert_eq!((keep.status.as_str(), keep.kind.as_str(), keep.path.as_str()), ("modified", "file", "keep.txt"));
    assert_eq!(keep.size, Some(8));
    assert!(keep.mtime.is_some() && keep.revision.is_some() && keep.commit_revision.is_some());
    assert_eq!(keep.commit_author.as_deref().map(str::is_empty), Some(false));
    assert!(keep.commit_date.is_some());
    assert!(!keep.locked && keep.lock.is_none() && !keep.needs_lock && !keep.has_props);

    let sheet = item(&items, "sheet.xlsx");
    assert!(sheet.needs_lock && sheet.has_props && sheet.props == ["svn:needs-lock"]);
    assert!(sheet.readonly, "a needs-lock file is read-only until it is locked");

    let locked = item(&items, "locked.txt");
    assert!(locked.locked);
    let lock = locked.lock.as_ref().unwrap();
    assert_eq!(lock.comment.as_deref(), Some("mine"));
    assert!(lock.created.is_some() && !lock.owner.is_empty());

    let new = item(&items, "new.txt");
    assert_eq!((new.status.as_str(), new.moved_from.as_deref(), new.copied), ("added", Some("old.txt"), true));
    let old = item(&items, "old.txt");
    assert_eq!((old.status.as_str(), old.moved_to.as_deref()), ("deleted", Some("new.txt")));
    assert_eq!(old.kind, "file", "kind of an item that is not on disk comes from svn");
    assert_eq!(item(&items, "removed.txt").status, "deleted");
    let gone = item(&items, "gone.txt");
    assert_eq!((gone.status.as_str(), gone.mtime, gone.size), ("missing", None, None));
    assert_eq!(item(&items, "untracked.txt").status, "unversioned");
    assert_eq!(item(&items, "untracked.txt").revision, None);

    let libs = item(&items, "libs");
    assert_eq!(libs.kind, "dir");
    assert!(libs.has_props && libs.props == ["svn:externals"]);
    assert_eq!(libs.child_changes, None, "no status is known yet");
    let root_item = item(&items, "sub");
    assert_eq!((root_item.kind.as_str(), root_item.size), ("dir", None));

    // Ignored items on request; directory counts from a status.
    let all = list::list_dir(&wc, ".", true, Some(&Default::default())).await.unwrap();
    assert_eq!(item(&all, "build.log").status, "ignored");
    assert_eq!(item(&all, "sub").child_changes, Some(0));

    // Children of a directory carry their path from the root; an external's checkout is marked.
    let sub = list::list_dir(&wc, "sub", false, None).await.unwrap();
    assert_eq!(sub.len(), 1);
    assert_eq!((sub[0].path.as_str(), sub[0].name.as_str()), ("sub/inner.txt", "inner.txt"));
    assert!(list::list_dir(&wc, "nope", false, None).await.is_err());
    assert!(list::list_dir(&wc, "../x", false, None).await.is_err());
}

#[test]
fn external_definitions_name_their_local_directories() {
    assert_eq!(externals_dirs("-r 1 ^/sub vendor\nhttp://h/r/x lib/x\n# note\nold ../rel/path\n"), ["vendor", "lib", "old"]);
    assert_eq!(externals_dirs("^/a@12 deps/a\n"), ["deps"]);
    assert!(externals_dirs("").is_empty());
}

#[tokio::test]
async fn external_directories_and_untracked_directories_are_listed() {
    if !tools_available() {
        return;
    }
    let fx = Fixture::new();
    let wc = fx.seeded("a", &[("sub/inner.txt", "i\n"), ("libs/x.txt", "x\n")]);
    let root = Path::new(&wc);
    propset_file(root, "svn:externals", "^/sub vendor\n", "libs");
    svn(&["commit", "-m", "ext"], root);
    svn(&["update"], root);
    // The external is checked out below libs.
    assert!(root.join("libs/vendor/inner.txt").exists());
    let libs = list::list_dir(&wc, "libs", false, None).await.unwrap();
    let vendor = item(&libs, "vendor");
    assert!(vendor.external, "{vendor:?}");
    assert!(!item(&libs, "x.txt").external);

    // A directory svn does not track is listed from the disk.
    std::fs::create_dir_all(root.join("loose/deep")).unwrap();
    write(&wc, "loose/a.txt", "a\n");
    let loose = list::list_dir(&wc, "loose", false, None).await.unwrap();
    assert_eq!(loose.len(), 2);
    assert!(loose.iter().all(|i| i.status == "unversioned"));
    assert_eq!(item(&loose, "deep").kind, "dir");
    assert_eq!(item(&loose, "a.txt").path, "loose/a.txt");
}

#[tokio::test]
async fn child_changes_count_the_changed_items_below_each_directory() {
    use crate::files::list::counts_from_status;
    if !tools_available() {
        return;
    }
    let fx = Fixture::new();
    let wc = fx.seeded("a", &[("src/a.rs", "a\n"), ("src/deep/b.rs", "b\n"), ("docs/d.md", "d\n"), ("top.txt", "t\n")]);
    write(&wc, "src/a.rs", "a2\n");
    write(&wc, "src/deep/b.rs", "b2\n");
    write(&wc, "top.txt", "t2\n");
    let status = ops::status(&wc).await.unwrap();
    let counts = counts_from_status(&status, ".");
    assert_eq!(counts.get("src"), Some(&2));
    assert_eq!(counts.get("docs"), None);
    let items = list::list_dir(&wc, "", false, Some(&counts)).await.unwrap();
    assert_eq!(item(&items, "src").child_changes, Some(2));
    assert_eq!(item(&items, "docs").child_changes, Some(0));
    assert_eq!(item(&items, "top.txt").child_changes, None);
    let inner = counts_from_status(&status, "src");
    assert_eq!(inner.get("src/deep"), Some(&1));
}

#[tokio::test]
async fn item_detail_has_info_props_and_the_last_message() {
    if !tools_available() {
        return;
    }
    let fx = Fixture::new();
    let wc = fx.seeded("a", &[("f.txt", "one\n")]);
    let root = Path::new(&wc);
    svn(&["propset", "my:note", "line one\nline two\n", "f.txt"], root);
    svn(&["commit", "-m", "set the note"], root);
    svn(&["update"], root);
    svn(&["lock", "-m", "busy", "f.txt"], root);
    let d = list::item_detail(&wc, "f.txt").await.unwrap();
    assert!(d.versioned && d.exists_on_disk);
    assert_eq!((d.kind.as_deref(), d.size), (Some("file"), Some(4)));
    assert!(d.url.as_deref().unwrap().ends_with("/repo/f.txt"), "{:?}", d.url);
    assert!(d.repository_root.as_deref().unwrap().ends_with("/repo"));
    assert_eq!(d.relative_url.as_deref(), Some("^/f.txt"));
    assert_eq!((d.revision, d.last_changed_revision), (Some(2), Some(2)));
    assert_eq!(d.last_message.as_deref(), Some("set the note"));
    assert!(d.last_changed_author.is_some() && d.last_changed_date.is_some());
    assert_eq!(d.props.len(), 1);
    assert_eq!((d.props[0].name.as_str(), d.props[0].value.as_str()), ("my:note", "line one\nline two\n"));
    assert_eq!(d.lock.as_ref().and_then(|l| l.comment.as_deref()), Some("busy"));

    write(&wc, "new.txt", "n\n");
    let u = list::item_detail(&wc, "new.txt").await.unwrap();
    assert!(!u.versioned && u.exists_on_disk && u.url.is_none() && u.props.is_empty());
    assert!(list::item_detail(&wc, "/etc/passwd").await.is_err());
}

#[tokio::test]
async fn status_carries_moved_from_and_moved_to() {
    if !tools_available() {
        return;
    }
    let fx = Fixture::new();
    let wc = fx.seeded("a", &[("a.txt", "a\n"), ("d/c.txt", "c\n")]);
    let root = Path::new(&wc);
    svn(&["move", "a.txt", "b.txt"], root);
    svn(&["move", "d/c.txt", "d/c2.txt"], root);
    let all = ops::status(&wc).await.unwrap();
    let find = |p: &str| all.iter().find(|s| s.path == p).unwrap().clone();
    assert_eq!(find("b.txt").moved_from.as_deref(), Some("a.txt"));
    assert_eq!(find("a.txt").moved_to.as_deref(), Some("b.txt"));
    assert_eq!(find("d/c2.txt").moved_from.as_deref(), Some("d/c.txt"));
    // A status of single paths gets the partner relative to the root too.
    let some = ops::status_targets(&wc, &s(&["d/c.txt", "b.txt"])).await.unwrap();
    let one = |p: &str| some.iter().find(|s| s.path == p).unwrap().clone();
    assert_eq!(one("d/c.txt").moved_to.as_deref(), Some("d/c2.txt"));
    assert_eq!(one("b.txt").moved_from.as_deref(), Some("a.txt"));
    let json = serde_json::to_value(find("b.txt")).unwrap();
    assert_eq!(json["moved_from"], "a.txt");
}

#[tokio::test]
async fn a_directory_of_twenty_thousand_files_lists_within_three_seconds() {
    if !tools_available() {
        return;
    }
    let fx = Fixture::new();
    let seed = fx.root.join("seed");
    let big = seed.join("big");
    std::fs::create_dir_all(&big).unwrap();
    for i in 0..20_000 {
        std::fs::write(big.join(format!("file-{i:05}.txt")), format!("content {i}\n")).unwrap();
    }
    svn(&["import", "-q", "-m", "import", seed.to_str().unwrap(), &fx.url], &fx.root);
    let wc = fx.checkout("a");
    for i in 0..50 {
        write(&wc, &format!("big/file-{i:05}.txt"), "changed\n");
    }
    write(&wc, "big/new.txt", "n\n");
    let counts = Default::default();
    let started = std::time::Instant::now();
    let items = list::list_dir(&wc, "big", false, Some(&counts)).await.unwrap();
    let took = started.elapsed();
    assert_eq!(items.len(), 20_001);
    assert_eq!(items.iter().filter(|i| i.status == "modified").count(), 50);
    assert!(took.as_secs_f64() < 3.0, "listing 20000 items took {took:?}");
}

// ---- locks --------------------------------------------------------------------

#[tokio::test]
async fn lock_unlock_and_the_lock_state_seen_from_each_working_copy() {
    if !tools_available() {
        return;
    }
    let fx = Fixture::new();
    let a = fx.seeded("a", &[("doc.xlsx", "x\n"), ("other.txt", "o\n")]);
    let b = fx.checkout("b");

    let out = locks::lock(&a, &s(&["doc.xlsx"]), "editing the budget", false, &none()).await.unwrap();
    assert_eq!(out.done, ["doc.xlsx"]);
    // Locking again with the same working copy is not an error.
    let again = locks::lock(&a, &s(&["doc.xlsx"]), "", false, &none()).await.unwrap();
    assert_eq!(again.done, ["doc.xlsx"]);

    let mine = locks::lock_info(&a, "doc.xlsx", &none()).await.unwrap();
    assert_eq!(mine.state, "mine");
    assert_eq!(mine.server.as_ref().and_then(|l| l.comment.as_deref()), Some("editing the budget"));
    assert!(mine.local.is_some() && mine.server.as_ref().unwrap().created.is_some());

    // Another working copy and another user: the lock is somebody else's.
    let other = locks::lock_info(&b, "doc.xlsx", &bob()).await.unwrap();
    assert_eq!(other.state, "other");
    assert!(other.local.is_none());
    let owner = other.server.unwrap();
    assert!(!owner.owner.is_empty());
    let failure = err(locks::lock(&b, &s(&["doc.xlsx"]), "me too", false, &bob()).await.unwrap_err());
    assert_eq!(failure.kind, ErrorKind::LockedByOther);
    let json = serde_json::to_value(&failure).unwrap();
    assert_eq!(json["kind"], "locked_by_other");
    assert_eq!(json["owner"], owner.owner.as_str());
    assert_eq!(json["comment"], "editing the budget");
    assert_eq!(json["target"], "doc.xlsx");

    // One item works and one does not: the call succeeds and lists the failure.
    let mixed = locks::lock(&b, &s(&["other.txt", "doc.xlsx"]), "", false, &bob()).await.unwrap();
    assert_eq!(mixed.done, ["other.txt"]);
    assert_eq!(mixed.failed.len(), 1);
    assert_eq!((mixed.failed[0].path.as_str(), mixed.failed[0].error.kind), ("doc.xlsx", ErrorKind::LockedByOther));

    locks::unlock(&b, &s(&["other.txt"]), false, &bob()).await.unwrap();

    // Unlocking somebody else's lock needs force.
    let refused = err(locks::unlock(&b, &s(&["doc.xlsx"]), false, &bob()).await.unwrap_err());
    assert_eq!(refused.kind, ErrorKind::LockedByOther);
    // Force steals the lock, and the owner's working copy sees it taken.
    let stolen = locks::lock(&b, &s(&["doc.xlsx"]), "taking over", true, &bob()).await.unwrap();
    assert_eq!(stolen.done, ["doc.xlsx"]);
    assert_eq!(locks::lock_info(&a, "doc.xlsx", &none()).await.unwrap().state, "stolen");
    // Its token is not good any more.
    let lost = err(locks::unlock(&a, &s(&["doc.xlsx"]), false, &none()).await.unwrap_err());
    assert!(matches!(lost.kind, ErrorKind::LockLost | ErrorKind::LockedByOther), "{lost:?}");

    // A failed unlock drops the stale token: the lock now just looks like someone else's.
    assert_eq!(locks::lock_info(&a, "doc.xlsx", &none()).await.unwrap().state, "other");
    locks::unlock(&b, &s(&["doc.xlsx"]), false, &bob()).await.unwrap();

    // Break a lock from the other side: the first working copy keeps a dead token.
    locks::lock(&a, &s(&["other.txt"]), "", false, &none()).await.unwrap();
    locks::unlock(&b, &s(&["other.txt"]), true, &bob()).await.unwrap();
    assert_eq!(locks::lock_info(&a, "other.txt", &none()).await.unwrap().state, "broken");
    let dead = err(locks::unlock(&a, &s(&["other.txt"]), false, &none()).await.unwrap_err());
    assert_eq!(dead.kind, ErrorKind::LockLost);
    assert_eq!(serde_json::to_value(&dead).unwrap()["kind"], "lock_lost");
    // Force drops a stale token as well.
    locks::lock(&a, &s(&["other.txt"]), "", false, &none()).await.unwrap();
    locks::unlock(&b, &s(&["other.txt"]), true, &bob()).await.unwrap();
    locks::unlock(&a, &s(&["other.txt"]), true, &none()).await.unwrap();
    assert_eq!(locks::lock_info(&a, "other.txt", &none()).await.unwrap().state, "none");

    // Plain unlock of an own lock.
    locks::lock(&a, &s(&["doc.xlsx"]), "", false, &none()).await.unwrap();
    locks::unlock(&a, &s(&["doc.xlsx"]), false, &none()).await.unwrap();
    assert_eq!(locks::lock_info(&a, "doc.xlsx", &none()).await.unwrap().state, "none");

    // Not lockable: directories, untracked files, nothing selected.
    std::fs::create_dir(Path::new(&a).join("dir")).unwrap();
    assert!(locks::lock(&a, &s(&["dir"]), "", false, &none()).await.is_err());
    write(&a, "new.txt", "n\n");
    assert!(locks::lock(&a, &s(&["new.txt"]), "", false, &none()).await.is_err());
    assert!(locks::lock(&a, &[], "", false, &none()).await.is_err());
}

// ---- ignore -------------------------------------------------------------------

#[tokio::test]
async fn ignore_file_pattern_and_dir_then_unignore_with_a_snapshot() {
    if !tools_available() {
        return;
    }
    let fx = Fixture::new();
    let wc = fx.seeded("a", &[("keep.txt", "k\n"), ("src/main.rs", "m\n")]);
    write(&wc, "debug.log", "l\n");
    write(&wc, "src/trace.log", "t\n");
    write(&wc, "scratch.tmp", "s\n");
    std::fs::create_dir(Path::new(&wc).join("build")).unwrap();
    write(&wc, "build/out.o", "o\n");

    // Preview writes nothing.
    let preview = ignore::preview(&wc, &s(&["debug.log", "src/trace.log"]), Mode::Pattern).await.unwrap();
    assert_eq!(preview.len(), 2);
    assert_eq!((preview[0].dir.as_str(), preview[0].before.as_str(), preview[0].after.as_str()), (".", "", "*.log\n"));
    assert_eq!(preview[1].dir, "src");
    assert_eq!(preview[1].added, ["*.log"]);
    assert!(!svn(&["proplist"], Path::new(&wc)).contains("svn:ignore"));

    let done = ignore::ignore(&fx.env, &wc, &s(&["debug.log"]), Mode::Pattern).await.unwrap();
    assert!(done.snapshot_id.is_some());
    assert_eq!(svn(&["propget", "svn:ignore", "--strict", "."], Path::new(&wc)), "*.log\n");
    assert_eq!(code(&wc, "debug.log"), "I");
    assert!(!svn(&["status"], Path::new(&wc)).contains("debug.log"));
    ignore::ignore(&fx.env, &wc, &s(&["scratch.tmp"]), Mode::File).await.unwrap();
    ignore::ignore(&fx.env, &wc, &s(&["build"]), Mode::Dir).await.unwrap();
    assert_eq!(svn(&["propget", "svn:ignore", "--strict", "."], Path::new(&wc)), "*.log\nscratch.tmp\nbuild\n");
    // The same entry twice adds nothing and stores no snapshot.
    let twice = ignore::ignore(&fx.env, &wc, &s(&["debug.log"]), Mode::Pattern).await.unwrap();
    assert!(twice.snapshot_id.is_none() && twice.changes[0].added.is_empty());

    // Refusals: tracked files, no extension, wildcard names, directory mode on a file, nothing.
    assert!(ignore::ignore(&fx.env, &wc, &s(&["keep.txt"]), Mode::File).await.is_err());
    write(&wc, "Makefile", "m\n");
    assert!(ignore::ignore(&fx.env, &wc, &s(&["Makefile"]), Mode::Pattern).await.is_err());
    write(&wc, "a*b.txt", "x\n");
    assert!(ignore::ignore(&fx.env, &wc, &s(&["a*b.txt"]), Mode::File).await.is_err());
    assert!(ignore::ignore(&fx.env, &wc, &s(&["Makefile"]), Mode::Dir).await.is_err());
    assert!(ignore::ignore(&fx.env, &wc, &[], Mode::File).await.is_err());
    assert!(ignore::ignore(&fx.env, &wc, &s(&["ghost.txt"]), Mode::File).await.is_err());
    assert!(Mode::parse("everything").is_err());

    // Unignore removes the exact line only.
    let un = ignore::unignore(&fx.env, &wc, "scratch.tmp").await.unwrap();
    assert_eq!(un.changes[0].removed, ["scratch.tmp"]);
    assert_eq!(svn(&["propget", "svn:ignore", "--strict", "."], Path::new(&wc)), "*.log\nbuild\n");
    assert_eq!(code(&wc, "scratch.tmp"), "?");
    // A name only a wildcard covers: pattern_match with the lines.
    let covered = err(ignore::unignore(&fx.env, &wc, "debug.log").await.unwrap_err());
    assert_eq!(covered.kind, ErrorKind::PatternMatch);
    let json = serde_json::to_value(&covered).unwrap();
    assert_eq!(json["kind"], "pattern_match");
    assert_eq!(json["patterns"][0], "*.log");
    // Not ignored at all.
    assert!(ignore::unignore(&fx.env, &wc, "keep.txt").await.is_err());
    // Removing the last line removes the property.
    ignore::unignore(&fx.env, &wc, "build").await.unwrap();
    let rest = ignore::unignore(&fx.env, &wc, "build").await;
    assert!(rest.is_err());

    // The snapshot of the first change restores the property text from before it.
    let id = done.snapshot_id.unwrap();
    let result = restore::restore(&fx.env, &wc, &id, &[], &Default::default(), None).await.unwrap();
    assert_eq!((result.restored, result.failed), (1, 0), "{result:?}");
    assert!(!svn(&["proplist"], Path::new(&wc)).contains("svn:ignore"));
    let snaps = crate::snapshot::query::list(&fx.env, &wc);
    assert!(snaps.iter().any(|s| s.kind == "ignore"));
}

#[tokio::test]
async fn ignore_in_a_subdirectory_and_in_an_untracked_one() {
    if !tools_available() {
        return;
    }
    let fx = Fixture::new();
    let wc = fx.seeded("a", &[("src/main.rs", "m\n")]);
    write(&wc, "src/note.txt", "n\n");
    std::fs::create_dir_all(Path::new(&wc).join("loose")).unwrap();
    write(&wc, "loose/x.txt", "x\n");
    ignore::ignore(&fx.env, &wc, &s(&["src/note.txt"]), Mode::File).await.unwrap();
    assert_eq!(svn(&["propget", "svn:ignore", "--strict", "src"], Path::new(&wc)), "note.txt\n");
    // The parent of an untracked item has to be tracked.
    let refused = ignore::ignore(&fx.env, &wc, &s(&["loose/x.txt"]), Mode::File).await;
    assert!(matches!(refused, Err(SvnError::Refused(_))), "{refused:?}");
}

#[test]
fn glob_matching_follows_svn_ignore_rules() {
    use super::ignore::glob_match;
    assert!(glob_match("*.log", "a.log"));
    assert!(glob_match("*.log", ".log"));
    assert!(!glob_match("*.log", "a.logx"));
    assert!(glob_match("build?", "build1"));
    assert!(glob_match("[ab]*.o", "apple.o"));
    assert!(!glob_match("[!ab]*.o", "apple.o"));
    assert!(glob_match("[a-c]x", "bx"));
    assert!(glob_match("a\\*b", "a*b"));
    assert!(!glob_match("a\\*b", "axb"));
    assert!(glob_match("exact", "exact") && !glob_match("exact", "exact2"));
}

// ---- properties ---------------------------------------------------------------

#[tokio::test]
async fn properties_are_set_multi_line_deleted_validated_and_snapshotted() {
    if !tools_available() {
        return;
    }
    let fx = Fixture::new();
    let wc = fx.seeded("a", &[("f.txt", "one\n"), ("dir/g.txt", "g\n")]);
    let root = Path::new(&wc);
    let set = props::set(&fx.env, &wc, "f.txt", "doc:notes", "first line\nsecond line\n").await.unwrap();
    assert!(set.snapshot_id.is_some());
    assert_eq!(svn(&["propget", "doc:notes", "--strict", "f.txt"], root), "first line\nsecond line\n");
    props::set(&fx.env, &wc, "f.txt", "svn:eol-style", "native").await.unwrap();
    props::set(&fx.env, &wc, "f.txt", "svn:needs-lock", "*").await.unwrap();
    props::set(&fx.env, &wc, "f.txt", "svn:executable", "*").await.unwrap();
    props::set(&fx.env, &wc, "dir", "svn:externals", "^/dir sub\n").await.unwrap();

    // Validation.
    let bad = err(props::set(&fx.env, &wc, "f.txt", "svn:eol-style", "windows").await.unwrap_err());
    assert_eq!(bad.kind, ErrorKind::InvalidValue);
    assert_eq!(serde_json::to_value(&bad).unwrap()["kind"], "invalid_value");
    assert_eq!(err(props::set(&fx.env, &wc, "f.txt", "svn:needs-lock", "yes").await.unwrap_err()).kind, ErrorKind::InvalidValue);
    assert_eq!(err(props::set(&fx.env, &wc, "f.txt", "svn:executable", "").await.unwrap_err()).kind, ErrorKind::InvalidValue);
    assert_eq!(err(props::set(&fx.env, &wc, "f.txt", "bad name", "x").await.unwrap_err()).kind, ErrorKind::InvalidName);
    assert_eq!(err(props::set(&fx.env, &wc, "f.txt", "-x", "x").await.unwrap_err()).kind, ErrorKind::InvalidName);
    // svn's own check of svn:externals is passed on as it is.
    let ext = err(props::set(&fx.env, &wc, "dir", "svn:externals", "not an external definition at all").await.unwrap_err());
    assert_eq!(ext.kind, ErrorKind::Other);
    assert!(ext.message.contains("svn:"), "{}", ext.message);
    // Unknown target.
    assert!(props::set(&fx.env, &wc, "ghost.txt", "a:b", "c").await.is_err());
    assert!(props::set(&fx.env, &wc, "../f.txt", "a:b", "c").await.is_err());

    let removed = props::delete(&fx.env, &wc, "f.txt", "svn:eol-style").await.unwrap();
    assert!(removed.snapshot_id.is_some());
    assert!(!svn(&["proplist", "f.txt"], root).contains("svn:eol-style"));
    // A failed set leaves no snapshot behind.
    let before = crate::snapshot::query::list(&fx.env, &wc).len();
    assert!(props::set(&fx.env, &wc, "f.txt", "svn:eol-style", "windows").await.is_err());
    assert_eq!(crate::snapshot::query::list(&fx.env, &wc).len(), before);

    // The snapshot of the delete brings the property back; file content is not touched.
    write(&wc, "f.txt", "edited after\n");
    let id = removed.snapshot_id.unwrap();
    let result = restore::restore(&fx.env, &wc, &id, &[], &Default::default(), None).await.unwrap();
    assert_eq!((result.restored, result.failed), (1, 0), "{result:?}");
    assert_eq!(svn(&["propget", "svn:eol-style", "--strict", "f.txt"], root), "native");
    assert_eq!(read(&wc, "f.txt"), "edited after\n");
    // And the first snapshot undoes the first set: the note is gone again.
    let first = set.snapshot_id.unwrap();
    restore::restore(&fx.env, &wc, &first, &[], &Default::default(), None).await.unwrap();
    assert!(!svn(&["proplist", "f.txt"], root).contains("doc:notes"));
}

// ---- rename, move, delete ---------------------------------------------------------

fn remove_for_test(p: &Path) -> Result<(), String> {
    if p.is_dir() {
        std::fs::remove_dir_all(p).map_err(|e| e.to_string())
    } else {
        std::fs::remove_file(p).map_err(|e| e.to_string())
    }
}

/// `svn status` lines of the working copy, sorted, without the moved-from / moved-to notes.
fn lines(wc: &str) -> Vec<String> {
    let mut out: Vec<String> = svn(&["status"], Path::new(wc))
        .lines()
        .filter(|l| !l.trim().is_empty() && !l.trim_start().starts_with('>'))
        .map(|l| l.to_string())
        .collect();
    out.sort();
    out
}

#[tokio::test]
async fn rename_a_file_then_undo_it() {
    if !tools_available() {
        return;
    }
    let fx = Fixture::new();
    let wc = fx.seeded("a", &[("old.txt", "content\n"), ("keep.txt", "k\n")]);
    let result = moves::move_one(&fx.env, &wc, "old.txt", "new.txt").await.unwrap();
    assert_eq!(result.moved.len(), 1);
    assert!(result.moved[0].tracked);
    assert_eq!(code(&wc, "new.txt"), "A");
    assert_eq!(code(&wc, "old.txt"), "D");
    assert_eq!(read(&wc, "new.txt"), "content\n");
    let all = ops::status(&wc).await.unwrap();
    assert_eq!(all.iter().find(|s| s.path == "new.txt").unwrap().moved_from.as_deref(), Some("old.txt"));

    let id = result.snapshot_id.unwrap();
    let listed = crate::snapshot::query::list(&fx.env, &wc);
    let snap = listed.iter().find(|s| s.id == id).unwrap();
    assert_eq!(snap.kind, "move");
    assert!(snap.undoable, "a move snapshot can be undone");

    let undo = moves::undo_move(&fx.env, &wc, &id).await.unwrap();
    assert_eq!((undo.restored, undo.failed.len()), (1, 0));
    assert_eq!(lines(&wc), Vec::<String>::new(), "back to a clean working copy");
    assert_eq!(read(&wc, "old.txt"), "content\n");
    assert!(!Path::new(&wc).join("new.txt").exists());
    // Undone once.
    assert!(moves::undo_move(&fx.env, &wc, &id).await.is_err());
    assert!(!crate::snapshot::query::list(&fx.env, &wc).iter().find(|s| s.id == id).unwrap().undoable);
}

fn temp_leftovers(wc: &str) -> Vec<String> {
    fn walk(dir: &Path, out: &mut Vec<String>) {
        for entry in std::fs::read_dir(dir).into_iter().flatten().flatten() {
            let name = entry.file_name().to_string_lossy().into_owned();
            if name == ".svn" {
                continue;
            }
            if name.starts_with(".opensvn-") {
                out.push(entry.path().display().to_string());
            }
            if entry.path().is_dir() {
                walk(&entry.path(), out);
            }
        }
    }
    let mut out = Vec::new();
    walk(Path::new(wc), &mut out);
    out
}

#[test]
fn opensvn_temporary_names_are_recognised_exactly() {
    use crate::svn::parser::{has_temp_component, is_temp_name};
    assert!(is_temp_name(".opensvn-undo-123-4"));
    assert!(is_temp_name(".opensvn-rename-1-0"));
    assert!(has_temp_component("src/.opensvn-fix-9-9/a.txt"));
    assert!(!is_temp_name(".opensvn-notes"));
    assert!(!is_temp_name(".opensvn-undo-x-4"));
    assert!(!is_temp_name(".opensvn"));
    assert!(!has_temp_component("src/opensvn-undo-1-2.txt"));
}

#[tokio::test]
async fn temporary_names_are_not_listed_and_fifty_undo_rounds_leave_none() {
    if !tools_available() {
        return;
    }
    let fx = Fixture::new();
    let wc = fx.seeded("a", &[("src/old.txt", "content\n")]);
    for _ in 0..50 {
        let result = moves::move_one(&fx.env, &wc, "src/old.txt", "src/new.txt").await.unwrap();
        let undo = moves::undo_move(&fx.env, &wc, result.snapshot_id.as_deref().unwrap()).await.unwrap();
        assert_eq!((undo.restored, undo.failed.len()), (1, 0));
        assert_eq!(temp_leftovers(&wc), Vec::<String>::new());
    }
    assert_eq!(read(&wc, "src/old.txt"), "content\n");
    // A leftover with the exact temporary shape is hidden from the list and from status.
    write(&wc, "src/.opensvn-undo-42-7", "stale\n");
    write(&wc, "src/.opensvn-notes", "mine\n");
    let counts = Default::default();
    let names: Vec<String> = list::list_dir(&wc, "src", false, Some(&counts)).await.unwrap().into_iter().map(|i| i.name).collect();
    assert!(!names.contains(&".opensvn-undo-42-7".to_string()), "{names:?}");
    assert!(names.contains(&".opensvn-notes".to_string()), "a user's file with a similar name stays: {names:?}");
    let status = ops::status(&wc).await.unwrap();
    assert!(!status.iter().any(|s| s.path.contains(".opensvn-undo-42-7")));
}

#[cfg(unix)]
#[tokio::test]
async fn a_failed_undo_puts_the_item_back_and_leaves_no_temporary_file() {
    use std::os::unix::fs::PermissionsExt;
    if !tools_available() {
        return;
    }
    let fx = Fixture::new();
    let wc = fx.seeded("a", &[("d/sub/f.txt", "inside\n"), ("d/top.txt", "top\n")]);
    let moved = moves::move_one(&fx.env, &wc, "d", "e").await.unwrap();
    let locked = Path::new(&wc).join("e/sub");
    std::fs::set_permissions(&locked, std::fs::Permissions::from_mode(0o555)).unwrap();
    let undo = moves::undo_move(&fx.env, &wc, moved.snapshot_id.as_deref().unwrap()).await;
    std::fs::set_permissions(&locked, std::fs::Permissions::from_mode(0o755)).unwrap();
    let undo = undo.unwrap();
    assert_eq!(undo.failed.len(), 1, "{undo:?}");
    assert_eq!(temp_leftovers(&wc), Vec::<String>::new(), "{undo:?}");
    assert_eq!(read(&wc, "e/sub/f.txt"), "inside\n");
    assert_eq!(read(&wc, "e/top.txt"), "top\n");
}

#[tokio::test]
async fn the_working_copy_revision_is_the_highest_item_revision() {
    if !tools_available() {
        return;
    }
    let fx = Fixture::new();
    let wc = fx.seeded("a", &[("a.txt", "a\n"), ("b.txt", "b\n")]);
    write(&wc, "a.txt", "a2\n");
    svn(&["commit", "-m", "second"], Path::new(&wc));
    // The directory stays at the old revision, the committed file is newer.
    let own = ops::info(&wc).await.unwrap().revision;
    let newest = ops::working_revision(&wc).await.unwrap();
    assert!(newest > own, "{newest} vs {own}");
    let listed = list::list_dir(&wc, "", false, Some(&Default::default())).await.unwrap();
    assert_eq!(item(&listed, "a.txt").commit_revision, Some(newest));
    assert!(item(&listed, "b.txt").commit_revision.unwrap() < newest, "the column shows the last changed revision per file");
    assert_eq!(ops::max_wc_revision("<wc-status item=\"normal\" revision=\"3\"><wc-status revision=\"12\">"), 12);
}

#[tokio::test]
async fn moving_a_changed_file_and_undoing_leaves_the_changes_at_the_old_path() {
    if !tools_available() {
        return;
    }
    let fx = Fixture::new();
    let wc = fx.seeded("a", &[("doc.txt", "base\n"), ("other.txt", "o\n")]);
    let root = Path::new(&wc);
    write(&wc, "doc.txt", "base\nmy local edit\n");
    svn(&["propset", "my:flag", "on", "doc.txt"], root);
    // The target directory does not exist yet.
    let moved = moves::move_one(&fx.env, &wc, "doc.txt", "docs/2026/doc.txt").await.unwrap();
    assert_eq!(read(&wc, "docs/2026/doc.txt"), "base\nmy local edit\n");
    assert_eq!(code(&wc, "docs"), "A");
    assert!(svn(&["proplist", "docs/2026/doc.txt"], root).contains("my:flag"));
    // More edits after the move are kept by the undo.
    write(&wc, "docs/2026/doc.txt", "base\nmy local edit\nafter the move\n");

    let undo = moves::undo_move(&fx.env, &wc, moved.snapshot_id.as_deref().unwrap()).await.unwrap();
    assert!(undo.failed.is_empty(), "{undo:?}");
    assert_eq!(read(&wc, "doc.txt"), "base\nmy local edit\nafter the move\n");
    assert_eq!(code(&wc, "doc.txt"), "M");
    assert!(svn(&["proplist", "doc.txt"], root).contains("my:flag"), "the property change is still there");
    assert!(!root.join("docs").exists(), "the directories the move made are gone");
    assert_eq!(lines(&wc), vec!["MM      doc.txt".to_string()]);
}

#[tokio::test]
async fn move_into_an_untracked_directory_and_many_files_and_undo() {
    if !tools_available() {
        return;
    }
    let fx = Fixture::new();
    let wc = fx.seeded("a", &[("a.txt", "a\n"), ("b.txt", "b\n"), ("sub/c.txt", "c\n")]);
    std::fs::create_dir(Path::new(&wc).join("target")).unwrap(); // exists, svn does not know it
    write(&wc, "note.txt", "untracked\n");
    let result = moves::move_many(&fx.env, &wc, &s(&["a.txt", "b.txt", "note.txt", "sub"]), "target").await.unwrap();
    assert_eq!(result.moved.len(), 4);
    assert_eq!(result.moved.iter().filter(|m| m.tracked).count(), 3);
    assert_eq!(read(&wc, "target/a.txt"), "a\n");
    assert_eq!(read(&wc, "target/sub/c.txt"), "c\n");
    assert_eq!(read(&wc, "target/note.txt"), "untracked\n");
    assert_eq!(code(&wc, "target"), "A", "the existing folder was added to svn");
    assert_eq!(code(&wc, "target/note.txt"), "?");
    assert!(!Path::new(&wc).join("a.txt").exists());

    let undo = moves::undo_move(&fx.env, &wc, result.snapshot_id.as_deref().unwrap()).await.unwrap();
    assert!(undo.failed.is_empty(), "{undo:?}");
    assert_eq!(read(&wc, "a.txt"), "a\n");
    assert_eq!(read(&wc, "sub/c.txt"), "c\n");
    assert_eq!(read(&wc, "note.txt"), "untracked\n");
    assert_eq!(lines(&wc), vec!["?       note.txt".to_string(), "?       target".to_string()]);
}

#[tokio::test]
async fn moving_a_directory_keeps_changes_and_untracked_files_inside_it_through_an_undo() {
    if !tools_available() {
        return;
    }
    let fx = Fixture::new();
    let wc = fx.seeded("a", &[("src/a.rs", "a\n"), ("src/b.rs", "b\n"), ("dst/keep.txt", "k\n")]);
    let root = Path::new(&wc);
    write(&wc, "src/a.rs", "a changed\n");
    write(&wc, "src/extra.txt", "extra\n");
    svn(&["delete", "src/b.rs"], root);
    let moved = moves::move_one(&fx.env, &wc, "src", "dst/src").await.unwrap();
    assert_eq!(read(&wc, "dst/src/a.rs"), "a changed\n");
    assert_eq!(read(&wc, "dst/src/extra.txt"), "extra\n");
    assert!(moves::move_one(&fx.env, &wc, "dst", "dst/inside").await.is_err(), "not into itself");

    let undo = moves::undo_move(&fx.env, &wc, moved.snapshot_id.as_deref().unwrap()).await.unwrap();
    assert!(undo.failed.is_empty(), "{undo:?}");
    assert_eq!(read(&wc, "src/a.rs"), "a changed\n");
    assert_eq!(read(&wc, "src/extra.txt"), "extra\n");
    assert_eq!(code(&wc, "src/a.rs"), "M");
    assert_eq!(code(&wc, "src/b.rs"), "D", "the delete that was pending before the move is pending again");
    assert_eq!(code(&wc, "src/extra.txt"), "?");
    assert!(!root.join("dst/src").exists());
    assert_eq!(code(&wc, "dst"), "");
}

#[tokio::test]
async fn a_rename_that_only_changes_the_case_works_for_tracked_and_untracked_items() {
    if !tools_available() {
        return;
    }
    let fx = Fixture::new();
    let wc = fx.seeded("a", &[("readme.md", "r\n"), ("Docs/x.txt", "x\n")]);
    let result = moves::move_one(&fx.env, &wc, "readme.md", "README.md").await.unwrap();
    let names: Vec<String> =
        std::fs::read_dir(&wc).unwrap().flatten().map(|e| e.file_name().to_string_lossy().into_owned()).collect();
    assert!(names.contains(&"README.md".to_string()) && !names.contains(&"readme.md".to_string()), "{names:?}");
    assert_eq!(code(&wc, "README.md"), "A");
    assert_eq!(code(&wc, "readme.md"), "D");
    assert!(!lines(&wc).iter().any(|l| l.contains(".opensvn-")), "{:?}", lines(&wc));
    let undo = moves::undo_move(&fx.env, &wc, result.snapshot_id.as_deref().unwrap()).await.unwrap();
    assert!(undo.failed.is_empty(), "{undo:?}");
    let names: Vec<String> =
        std::fs::read_dir(&wc).unwrap().flatten().map(|e| e.file_name().to_string_lossy().into_owned()).collect();
    assert!(names.contains(&"readme.md".to_string()), "{names:?}");
    assert_eq!(lines(&wc), Vec::<String>::new());

    // A directory.
    moves::move_one(&fx.env, &wc, "Docs", "docs").await.unwrap();
    assert!(Path::new(&wc).join("docs/x.txt").exists());
    // An untracked file.
    write(&wc, "scratch.txt", "s\n");
    moves::move_one(&fx.env, &wc, "scratch.txt", "Scratch.txt").await.unwrap();
    let names: Vec<String> =
        std::fs::read_dir(&wc).unwrap().flatten().map(|e| e.file_name().to_string_lossy().into_owned()).collect();
    assert!(names.contains(&"Scratch.txt".to_string()), "{names:?}");
}

#[tokio::test]
async fn move_refusals() {
    if !tools_available() {
        return;
    }
    let fx = Fixture::new();
    let wc = fx.seeded("a", &[("a.txt", "a\n"), ("b.txt", "b\n"), ("gone.txt", "g\n"), ("dir/x.txt", "x\n")]);
    let kind = |e: SvnError| err(e).kind;
    // Target exists (also for a different case on a case-sensitive volume).
    let exists = err(moves::move_one(&fx.env, &wc, "a.txt", "b.txt").await.unwrap_err());
    assert_eq!(exists.kind, ErrorKind::TargetExists);
    assert_eq!(serde_json::to_value(&exists).unwrap()["kind"], "target_exists");
    write(&wc, "dir/a.txt", "already there\n");
    assert_eq!(kind(moves::move_many(&fx.env, &wc, &s(&["a.txt"]), "dir").await.unwrap_err()), ErrorKind::TargetExists);
    // Illegal names.
    for bad in ["a:b.txt", "q?.txt", "x/..", "tab\t.txt", "trailing.", "NUL.txt", " ", ".svn", "a|b"] {
        let result = moves::move_one(&fx.env, &wc, "a.txt", bad).await;
        assert!(result.is_err(), "{bad}");
    }
    assert_eq!(kind(moves::move_one(&fx.env, &wc, "a.txt", "w|x.txt").await.unwrap_err()), ErrorKind::InvalidName);
    // Same name, outside the working copy, the root, a missing source, a missing file.
    assert!(moves::move_one(&fx.env, &wc, "a.txt", "a.txt").await.is_err());
    assert!(moves::move_one(&fx.env, &wc, "a.txt", "../out.txt").await.is_err());
    assert!(moves::move_one(&fx.env, &wc, "a.txt", "/abs.txt").await.is_err());
    assert!(moves::move_one(&fx.env, &wc, ".", "x").await.is_err());
    assert!(moves::move_one(&fx.env, &wc, "nothing.txt", "x.txt").await.is_err());
    std::fs::remove_file(Path::new(&wc).join("gone.txt")).unwrap();
    assert!(matches!(moves::move_one(&fx.env, &wc, "gone.txt", "g2.txt").await, Err(SvnError::Refused(_))));
    assert!(moves::move_many(&fx.env, &wc, &s(&["a.txt"]), "nodir").await.is_err());
    assert!(moves::move_many(&fx.env, &wc, &[], ".").await.is_err());
    // Nothing was moved by any of this.
    assert_eq!(read(&wc, "a.txt"), "a\n");
}

#[tokio::test]
async fn delete_asks_before_it_loses_changes_and_can_be_undone() {
    if !tools_available() {
        return;
    }
    let fx = Fixture::new();
    let wc = fx.seeded("a", &[("clean.txt", "c\n"), ("edited.txt", "e\n"), ("dir/inner.txt", "i\n"), ("dir/sub/deep.txt", "d\n")]);
    let root = Path::new(&wc);

    // A clean file goes at once.
    let clean = moves::delete_with(&fx.env, &wc, &s(&["clean.txt"]), false, false, remove_for_test).await.unwrap();
    assert_eq!(code(&wc, "clean.txt"), "D");
    assert!(!root.join("clean.txt").exists());
    moves::undo_delete(&fx.env, &wc, clean.snapshot_id.as_deref().unwrap()).await.unwrap();
    assert_eq!(read(&wc, "clean.txt"), "c\n");
    assert_eq!(code(&wc, "clean.txt"), "");

    // A changed file and a directory with an untracked file: needs_force, nothing deleted.
    write(&wc, "edited.txt", "e\nlocal change\n");
    write(&wc, "dir/untracked.txt", "u\n");
    let asked = err(moves::delete_with(&fx.env, &wc, &s(&["edited.txt", "dir"]), false, false, remove_for_test).await.unwrap_err());
    assert_eq!(asked.kind, ErrorKind::NeedsForce);
    let json = serde_json::to_value(&asked).unwrap();
    assert_eq!(json["kind"], "needs_force");
    let items: Vec<(String, String)> =
        json["items"].as_array().unwrap().iter().map(|i| (i["path"].as_str().unwrap().into(), i["status"].as_str().unwrap().into())).collect();
    assert!(items.contains(&("edited.txt".into(), "modified".into())), "{items:?}");
    assert!(items.contains(&("dir/untracked.txt".into(), "unversioned".into())), "{items:?}");
    assert!(root.join("edited.txt").exists() && root.join("dir/untracked.txt").exists());
    assert!(crate::snapshot::query::list(&fx.env, &wc).iter().all(|s| s.kind != "delete" || s.undone));

    // With force: gone, snapshot taken; the undo brings back content, changes and untracked files.
    let forced = moves::delete_with(&fx.env, &wc, &s(&["edited.txt", "dir"]), false, true, remove_for_test).await.unwrap();
    assert!(!root.join("edited.txt").exists() && !root.join("dir").exists());
    assert_eq!(code(&wc, "edited.txt"), "D");
    let undo = moves::undo_delete(&fx.env, &wc, forced.snapshot_id.as_deref().unwrap()).await.unwrap();
    assert!(undo.failed.is_empty(), "{undo:?}");
    assert_eq!(read(&wc, "edited.txt"), "e\nlocal change\n");
    assert_eq!(code(&wc, "edited.txt"), "M");
    assert_eq!(read(&wc, "dir/untracked.txt"), "u\n");
    assert_eq!(read(&wc, "dir/sub/deep.txt"), "d\n");
    assert_eq!(lines(&wc), vec!["?       dir/untracked.txt".to_string(), "M       edited.txt".to_string()]);

    // keep_local leaves the file on disk; an untracked target goes through `remove`.
    write(&wc, "loose.txt", "l\n");
    let kept = moves::delete_with(&fx.env, &wc, &s(&["edited.txt"]), true, false, remove_for_test).await.unwrap();
    assert!(root.join("edited.txt").exists());
    assert_eq!(code(&wc, "edited.txt"), "D");
    moves::undo_delete(&fx.env, &wc, kept.snapshot_id.as_deref().unwrap()).await.unwrap();
    assert_eq!(code(&wc, "edited.txt"), "M");
    let loose = moves::delete_with(&fx.env, &wc, &s(&["loose.txt"]), false, false, remove_for_test).await.unwrap();
    assert!(!root.join("loose.txt").exists());
    moves::undo_delete(&fx.env, &wc, loose.snapshot_id.as_deref().unwrap()).await.unwrap();
    assert_eq!(read(&wc, "loose.txt"), "l\n");

    // Refusals.
    assert!(moves::delete_with(&fx.env, &wc, &s(&["ghost.txt"]), false, false, remove_for_test).await.is_err());
    assert!(moves::delete_with(&fx.env, &wc, &[], false, false, remove_for_test).await.is_err());
    assert!(moves::delete_with(&fx.env, &wc, &s(&["."]), false, false, remove_for_test).await.is_err());
    assert!(moves::undo_delete(&fx.env, &wc, forced.snapshot_id.as_deref().unwrap()).await.is_err(), "already undone");
}

#[tokio::test]
async fn deleting_a_file_that_was_only_added_can_be_undone() {
    if !tools_available() {
        return;
    }
    let fx = Fixture::new();
    let wc = fx.seeded("a", &[("base.txt", "b\n")]);
    write(&wc, "fresh.txt", "fresh\n");
    svn(&["add", "fresh.txt"], Path::new(&wc));
    let asked = err(moves::delete_with(&fx.env, &wc, &s(&["fresh.txt"]), false, false, remove_for_test).await.unwrap_err());
    assert_eq!(asked.kind, ErrorKind::NeedsForce);
    let done = moves::delete_with(&fx.env, &wc, &s(&["fresh.txt"]), false, true, remove_for_test).await.unwrap();
    assert!(!Path::new(&wc).join("fresh.txt").exists());
    moves::undo_delete(&fx.env, &wc, done.snapshot_id.as_deref().unwrap()).await.unwrap();
    assert_eq!(read(&wc, "fresh.txt"), "fresh\n");
    assert_eq!(code(&wc, "fresh.txt"), "A");
}

// ---- renames done in the file manager ------------------------------------------------

#[tokio::test]
async fn renames_done_in_the_finder_are_found_and_repaired() {
    if !tools_available() {
        return;
    }
    let fx = Fixture::new();
    let big = "line of text\n".repeat(200);
    let wc = fx.seeded(
        "a",
        &[
            ("report-2026.txt", "quarterly numbers\n"),
            ("notes/ideas.txt", "idea one\nidea two\n"),
            ("same-size-a.bin", "AAAA\n"),
            ("same-size-b.bin", "BBBB\n"),
            ("budget draft.txt", "budget numbers\n"),
            ("big.txt", &big),
            ("stays.txt", "stays\n"),
        ],
    );
    let root = Path::new(&wc);
    // The Finder renames: same content, new folder, the same size with another content.
    std::fs::rename(root.join("report-2026.txt"), root.join("report-final.txt")).unwrap();
    std::fs::create_dir(root.join("archive")).unwrap();
    std::fs::rename(root.join("notes/ideas.txt"), root.join("archive/ideas.txt")).unwrap();
    std::fs::remove_file(root.join("same-size-a.bin")).unwrap();
    write(&wc, "unrelated.bin", "CCCC\n");
    // Renamed and edited afterwards: only the name is alike.
    std::fs::remove_file(root.join("budget draft.txt")).unwrap();
    write(&wc, "budget draft v2.txt", "budget numbers, revised\n");
    std::fs::rename(root.join("big.txt"), root.join("big-copy.txt")).unwrap();

    let found = moves::rename_candidates(&wc).await.unwrap();
    let pair = |m: &str| found.iter().find(|c| c.missing == m).unwrap_or_else(|| panic!("{m} in {found:?}"));
    assert_eq!((pair("report-2026.txt").untracked.as_str(), pair("report-2026.txt").confidence), ("report-final.txt", "same_content"));
    assert_eq!((pair("notes/ideas.txt").untracked.as_str(), pair("notes/ideas.txt").confidence), ("archive/ideas.txt", "same_content"));
    assert_eq!(pair("big.txt").untracked, "big-copy.txt");
    assert_eq!(pair("budget draft.txt").untracked, "budget draft v2.txt");
    assert_eq!(pair("budget draft.txt").confidence, "similar_name");
    // Same size but different content is no content match.
    assert!(found.iter().all(|c| !(c.missing == "same-size-a.bin" && c.confidence == "same_content")), "{found:?}");
    assert!(found.len() <= moves::MAX_CANDIDATES);
    let json = serde_json::to_value(pair("big.txt")).unwrap();
    assert_eq!(json["confidence"], "same_content");

    // Repair the plain one.
    let fixed = moves::fix_rename(&fx.env, &wc, "report-2026.txt", "report-final.txt").await.unwrap();
    assert_eq!(code(&wc, "report-final.txt"), "A");
    assert_eq!(code(&wc, "report-2026.txt"), "D");
    assert_eq!(read(&wc, "report-final.txt"), "quarterly numbers\n");
    let all = ops::status(&wc).await.unwrap();
    assert_eq!(all.iter().find(|s| s.path == "report-final.txt").unwrap().moved_from.as_deref(), Some("report-2026.txt"));
    assert!(!Path::new(&wc).join(".opensvn-fix").exists());

    // Into a folder svn does not know yet, and the content edited after the rename.
    std::fs::write(root.join("archive/ideas.txt"), "idea one\nidea two\nidea three, written after the rename\n").unwrap();
    moves::fix_rename(&fx.env, &wc, "notes/ideas.txt", "archive/ideas.txt").await.unwrap();
    assert_eq!(read(&wc, "archive/ideas.txt"), "idea one\nidea two\nidea three, written after the rename\n");
    assert_eq!(code(&wc, "archive"), "A");
    assert_eq!(code(&wc, "archive/ideas.txt"), "A");
    let again = ops::status(&wc).await.unwrap();
    assert_eq!(again.iter().find(|s| s.path == "archive/ideas.txt").unwrap().moved_from.as_deref(), Some("notes/ideas.txt"));
    assert!(moves::rename_candidates(&wc).await.unwrap().iter().all(|c| c.missing != "notes/ideas.txt"));

    // Refusals.
    assert!(moves::fix_rename(&fx.env, &wc, "stays.txt", "unrelated.bin").await.is_err(), "not missing");
    assert!(moves::fix_rename(&fx.env, &wc, "same-size-a.bin", "stays.txt").await.is_err(), "not untracked");

    // The undo of a repair leaves what the file manager had made: the file at the new path.
    let id = fixed.snapshot_id.unwrap();
    let undo = moves::undo_move(&fx.env, &wc, &id).await.unwrap();
    assert!(undo.failed.is_empty(), "{undo:?}");
    assert_eq!(code(&wc, "report-final.txt"), "?");
    assert_eq!(code(&wc, "report-2026.txt"), "!");
    assert_eq!(read(&wc, "report-final.txt"), "quarterly numbers\n");
}

// ---- the RPC layer ------------------------------------------------------------

#[tokio::test]
async fn every_new_method_is_reachable_through_rpc_with_camel_case_parameters() {
    use serde_json::json;
    if !tools_available() {
        return;
    }
    let fx = Fixture::new();
    let wc = fx.seeded("a", &[("a.txt", "a\n"), ("b.xlsx", "b\n"), ("d/c.txt", "c\n"), ("e.txt", "e content\n")]);
    let (ctx, _rx) = crate::rpc::Ctx::for_test(fx.env.config_dir.clone());
    let call = |method: &'static str, params: serde_json::Value| {
        let ctx = ctx.clone();
        async move { crate::rpc::dispatch(&ctx, method, params).await }
    };

    let list = call("wc_list_dir", json!({"path": wc, "dir": "", "showIgnored": true})).await.unwrap();
    assert_eq!(list.as_array().unwrap().len(), 4);
    let first = &list[0];
    for key in ["name", "path", "kind", "status", "prop_status", "revision", "commit_revision", "commit_author", "commit_date", "locked", "lock", "switched", "external", "needs_lock", "has_props", "moved_from", "moved_to", "copied", "mtime", "size", "readonly", "child_changes"] {
        assert!(first.get(key).is_some(), "{key} missing in {first}");
    }
    let detail = call("wc_item_detail", json!({"path": wc, "target": "a.txt"})).await.unwrap();
    assert_eq!(detail["last_message"], "seed");

    let locked = call("svn_lock", json!({"path": wc, "targets": ["b.xlsx"], "comment": "mine", "force": false})).await.unwrap();
    assert_eq!(locked["done"][0], "b.xlsx");
    let info = call("svn_lock_info", json!({"path": wc, "target": "b.xlsx"})).await.unwrap();
    assert_eq!(info["state"], "mine");
    call("svn_unlock", json!({"path": wc, "targets": ["b.xlsx"]})).await.unwrap();

    write(&wc, "x.log", "l\n");
    let preview = call("svn_ignore_preview", json!({"path": wc, "targets": ["x.log"], "mode": "pattern"})).await.unwrap();
    assert_eq!(preview[0]["after"], "*.log\n");
    let ignored = call("svn_ignore", json!({"path": wc, "targets": ["x.log"], "mode": "pattern"})).await.unwrap();
    assert!(ignored["snapshot_id"].is_string());
    let covered = call("svn_unignore", json!({"path": wc, "target": "x.log"})).await.unwrap_err();
    assert_eq!(covered.kind, ErrorKind::PatternMatch);

    call("svn_prop_set", json!({"path": wc, "target": "a.txt", "name": "doc:k", "value": "v"})).await.unwrap();
    call("svn_prop_delete", json!({"path": wc, "target": "a.txt", "name": "doc:k"})).await.unwrap();
    // The working copy root takes properties too (its svn:ignore rules are edited this way).
    call("svn_prop_set", json!({"path": wc, "target": ".", "name": "doc:root", "value": "v"})).await.unwrap();
    call("svn_prop_delete", json!({"path": wc, "target": ".", "name": "doc:root"})).await.unwrap();

    let moved = call("svn_move", json!({"path": wc, "from": "a.txt", "to": "z.txt"})).await.unwrap();
    assert_eq!(moved["moved"][0]["to"], "z.txt");
    call("svn_file_op_undo", json!({"path": wc, "snapshotId": moved["snapshot_id"]})).await.unwrap();
    assert!(Path::new(&wc).join("a.txt").exists());
    let many = call("svn_move_many", json!({"path": wc, "sources": ["a.txt", "b.xlsx"], "destDir": "d"})).await.unwrap();
    assert_eq!(many["moved"].as_array().unwrap().len(), 2);

    write(&wc, "d/c.txt", "changed\n");
    let asked = call("svn_delete", json!({"path": wc, "targets": ["d/c.txt"]})).await.unwrap_err();
    assert_eq!(asked.kind, ErrorKind::NeedsForce);
    let deleted = call("svn_delete", json!({"path": wc, "targets": ["d/c.txt"], "keepLocal": true, "force": false})).await.unwrap();
    assert!(deleted["snapshot_id"].is_string());

    std::fs::remove_file(Path::new(&wc).join("e.txt")).unwrap();
    write(&wc, "d/renamed.txt", "e content\n");
    let found = call("svn_rename_candidates", json!({"path": wc})).await.unwrap();
    assert_eq!(found[0]["confidence"], "same_content");
    let fixed = call("svn_fix_rename", json!({"path": wc, "missing": "e.txt", "untracked": "d/renamed.txt"})).await.unwrap();
    assert!(fixed["snapshot_id"].is_string());
    assert!(crate::rpc::dispatch(&ctx, "svn_lock", json!({"path": wc})).await.is_err(), "targets are required");
}
