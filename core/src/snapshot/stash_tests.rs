// Stash tests against throw-away repositories. Skipped when svn is not installed.

use std::collections::HashMap;
use std::path::Path;

use super::tests::{code, read, s, svn, tools_available, write, Fixture};
use super::*;
use crate::changelist;
use crate::svn::executor::SvnError;

fn none_choices() -> HashMap<String, String> {
    HashMap::new()
}

fn overwrite(files: &[&str]) -> HashMap<String, String> {
    files.iter().map(|f| (f.to_string(), "overwrite".to_string())).collect()
}

fn clean(wc: &str) -> bool {
    svn(&["status"], Path::new(wc)).trim().is_empty()
}

#[tokio::test]
async fn stash_and_apply_bring_back_content_status_and_groups() {
    if !tools_available() {
        return;
    }
    let fx = Fixture::new();
    let cfg = &fx.env.config_dir;
    let wc = fx.seeded("wc", &[("a.txt", "a1\n"), ("中文.txt", "中一\n"), ("d.txt", "d1\n"), ("keep.txt", "k\n")]);
    write(&wc, "a.txt", "a2 local\n");
    write(&wc, "中文.txt", "中二 本地\n");
    svn(&["delete", "d.txt"], Path::new(&wc));
    write(&wc, "added.txt", "new file\n");
    svn(&["add", "added.txt"], Path::new(&wc));
    write(&wc, "未跟踪.txt", "untracked\n");
    std::fs::create_dir_all(Path::new(&wc).join("newdir")).unwrap();
    write(&wc, "newdir/x.txt", "in new dir\n");
    changelist::add(cfg, &wc, "重构", &s(&["a.txt", "added.txt"])).await.unwrap();

    let files = s(&["a.txt", "中文.txt", "d.txt", "added.txt", "未跟踪.txt", "newdir", "keep.txt"]);
    let saved = stash::save(&fx.env, &wc, "", &files, true, None).await.unwrap();
    assert!(saved.name.starts_with("贮藏 ") && saved.name.chars().count() == "贮藏 12-19 15:42".chars().count());
    assert_eq!(saved.stashed, 6);
    assert_eq!(saved.skipped, vec![stash::StashSkipped { path: "keep.txt".into(), reason: "unchanged" }]);

    // The working copy is clean and the files are back at their base.
    assert!(clean(&wc), "{}", svn(&["status"], Path::new(&wc)));
    assert_eq!(read(&wc, "a.txt"), "a1\n");
    assert_eq!(read(&wc, "d.txt"), "d1\n");
    assert!(!Path::new(&wc).join("added.txt").exists() && !Path::new(&wc).join("newdir").exists());
    // The group stays, without files.
    let groups = changelist::list(cfg, &wc).await.unwrap();
    assert_eq!((groups[0].name.as_str(), groups[0].local_only), ("重构", true));

    let list = stash::list(&fx.env, &wc);
    assert_eq!(list.len(), 1);
    assert_eq!(list[0].groups, vec!["重构".to_string()]);
    assert!(list[0].include_untracked && list[0].files_count == 6);
    // Stashes are not in the snapshot list.
    assert!(query::list(&fx.env, &wc).is_empty());

    let detail = stash::detail(&fx.env, &wc, &saved.id).await.unwrap();
    assert!(detail.files.iter().all(|f| !f.collides));
    let action = |p: &str| detail.files.iter().find(|f| f.path == p).unwrap().restore_action.clone();
    assert_eq!(action("a.txt"), "write");
    assert_eq!(action("added.txt"), "write_add");
    assert_eq!(action("d.txt"), "delete");
    assert_eq!(action("未跟踪.txt"), "write_untracked");
    let preview = stash::preview(&fx.env, &wc, &saved.id, "a.txt", "then").await.unwrap();
    assert_eq!((preview.added, preview.removed), (1, 1));

    // Apply and keep.
    let r = stash::apply(&fx.env, &wc, &saved.id, &[], &none_choices(), false, None).await.unwrap();
    assert_eq!((r.restored, r.kept, r.failed, r.dropped, r.remaining), (6, 0, 0, false, 6));
    assert_eq!(read(&wc, "a.txt"), "a2 local\n");
    assert_eq!(read(&wc, "中文.txt"), "中二 本地\n");
    assert_eq!(read(&wc, "newdir/x.txt"), "in new dir\n");
    assert_eq!(code(&wc, "a.txt"), "M");
    assert_eq!(code(&wc, "d.txt"), "D");
    assert_eq!(code(&wc, "added.txt"), "A");
    assert_eq!(code(&wc, "未跟踪.txt"), "?");
    let groups = changelist::groups_of(&wc).await.unwrap();
    assert_eq!(groups.get("a.txt").map(String::as_str), Some("重构"));
    assert_eq!(groups.get("added.txt").map(String::as_str), Some("重构"));
    assert_eq!(stash::list(&fx.env, &wc).len(), 1);

    stash::delete(&fx.env, &wc, &saved.id).unwrap();
    assert!(stash::list(&fx.env, &wc).is_empty());
    assert!(matches!(stash::delete(&fx.env, &wc, &saved.id), Err(SvnError::Refused(_))));
}

#[tokio::test]
async fn untracked_files_are_only_stashed_when_asked_and_nothing_to_stash_is_refused() {
    if !tools_available() {
        return;
    }
    let fx = Fixture::new();
    let wc = fx.seeded("wc", &[("a.txt", "a1\n")]);
    write(&wc, "u.txt", "u\n");
    let e = stash::save(&fx.env, &wc, "x", &s(&["u.txt", "a.txt"]), false, None).await.unwrap_err();
    assert!(matches!(e, SvnError::Refused(_)));
    assert_eq!(read(&wc, "u.txt"), "u\n");
    write(&wc, "a.txt", "a2\n");
    let r = stash::save(&fx.env, &wc, "只存已跟踪", &s(&["u.txt", "a.txt"]), false, None).await.unwrap();
    assert_eq!(r.stashed, 1);
    assert_eq!(r.skipped, vec![stash::StashSkipped { path: "u.txt".into(), reason: "unversioned" }]);
    assert_eq!(read(&wc, "u.txt"), "u\n");
}

#[tokio::test]
async fn a_stash_that_cannot_be_written_changes_nothing() {
    if !tools_available() {
        return;
    }
    let fx = Fixture::new();
    let wc = fx.seeded("wc", &[("a.txt", "a1\n")]);
    write(&wc, "a.txt", "a2\n");
    // The config directory is below a regular file: nothing can be stored there.
    let blocker = fx.root.join("blocker");
    std::fs::write(&blocker, "x").unwrap();
    let env = Env { config_dir: blocker.join("cfg"), max_file_bytes: DEFAULT_MAX_FILE_BYTES };
    let e = stash::save(&env, &wc, "x", &s(&["a.txt"]), false, None).await.unwrap_err();
    assert!(matches!(e, SvnError::SnapshotFailed(_)), "{e:?}");
    assert_eq!(read(&wc, "a.txt"), "a2\n");
    assert_eq!(code(&wc, "a.txt"), "M");
}

#[cfg(unix)]
#[tokio::test]
async fn a_failure_halfway_writes_everything_back() {
    use std::os::unix::fs::PermissionsExt;
    if !tools_available() {
        return;
    }
    let fx = Fixture::new();
    let cfg = &fx.env.config_dir;
    let wc = fx.seeded("wc", &[("a.txt", "a1\n")]);
    write(&wc, "a.txt", "a2\n");
    changelist::add(cfg, &wc, "g", &s(&["a.txt"])).await.unwrap();
    let ro = Path::new(&wc).join("ro");
    std::fs::create_dir_all(&ro).unwrap();
    write(&wc, "ro/x.txt", "x\n");
    std::fs::set_permissions(&ro, std::fs::Permissions::from_mode(0o555)).unwrap();
    if std::fs::write(ro.join("probe"), "").is_ok() {
        // Running as a user that ignores permissions (root): the failure cannot be provoked.
        std::fs::set_permissions(&ro, std::fs::Permissions::from_mode(0o755)).unwrap();
        return;
    }

    let result = stash::save(&fx.env, &wc, "x", &s(&["a.txt", "ro/x.txt"]), true, None).await;
    std::fs::set_permissions(&ro, std::fs::Permissions::from_mode(0o755)).unwrap();
    assert!(result.is_err());
    // The tracked change is back, in its group, and no stash is left.
    assert_eq!(read(&wc, "a.txt"), "a2\n");
    assert_eq!(code(&wc, "a.txt"), "M");
    assert_eq!(read(&wc, "ro/x.txt"), "x\n");
    let groups = changelist::groups_of(&wc).await.unwrap();
    assert_eq!(groups.get("a.txt").map(String::as_str), Some("g"));
    assert!(stash::list(&fx.env, &wc).is_empty());
}

#[tokio::test]
async fn applying_over_current_changes_keeps_or_overwrites_after_saving_a_snapshot() {
    if !tools_available() {
        return;
    }
    let fx = Fixture::new();
    let wc = fx.seeded("wc", &[("a.txt", "a1\n"), ("b.txt", "b1\n")]);
    write(&wc, "a.txt", "a stashed\n");
    write(&wc, "b.txt", "b stashed\n");
    let saved = stash::save(&fx.env, &wc, "两个", &s(&["a.txt", "b.txt"]), false, None).await.unwrap();
    write(&wc, "a.txt", "a changed since\n");

    let detail = stash::detail(&fx.env, &wc, &saved.id).await.unwrap();
    let a = detail.files.iter().find(|f| f.path == "a.txt").unwrap();
    let b = detail.files.iter().find(|f| f.path == "b.txt").unwrap();
    assert_eq!((a.collides, a.collide_reason), (true, Some("changed_now")));
    assert!(a.changed_at.is_some() && a.current_stats.is_some());
    assert!(!b.collides && b.collide_reason.is_none());
    // The current file against the stash.
    let against = stash::preview(&fx.env, &wc, &saved.id, "a.txt", "current").await.unwrap();
    assert!(against.added + against.removed > 0);

    // keep (the default): a.txt stays as it is.
    let r = stash::apply(&fx.env, &wc, &saved.id, &[], &none_choices(), false, None).await.unwrap();
    assert_eq!((r.restored, r.kept), (1, 1));
    assert_eq!(read(&wc, "a.txt"), "a changed since\n");
    assert_eq!(read(&wc, "b.txt"), "b stashed\n");
    assert!(r.new_snapshot_id.is_none());

    // overwrite: the current content is saved as a `restore` snapshot first.
    let r = stash::apply(&fx.env, &wc, &saved.id, &s(&["a.txt"]), &overwrite(&["a.txt"]), false, None).await.unwrap();
    assert_eq!(r.restored, 1);
    assert_eq!(read(&wc, "a.txt"), "a stashed\n");
    let snaps = query::list(&fx.env, &wc);
    assert_eq!(snaps.len(), 1);
    assert_eq!(snaps[0].kind, "restore");
    assert_eq!(snaps[0].id, r.new_snapshot_id.clone().unwrap());
    let snap = query::detail(&fx.env, &wc, &snaps[0].id).await.unwrap();
    assert_eq!(snap.files[0].path, "a.txt");
    let other = restore::restore(&fx.env, &wc, &snaps[0].id, &[], &none_choices(), None).await.unwrap();
    assert_eq!(other.kept, 1); // a.txt is not what the snapshot left behind: the usual "changed later" rule
}

#[tokio::test]
async fn a_file_whose_base_moved_on_is_a_collision_too() {
    if !tools_available() {
        return;
    }
    let fx = Fixture::new();
    let wc = fx.seeded("wc", &[("a.txt", "line1\nline2\n"), ("b.txt", "b\n")]);
    write(&wc, "a.txt", "line1\nmine\n");
    let saved = stash::save(&fx.env, &wc, "x", &s(&["a.txt"]), false, None).await.unwrap();
    // Someone else changes a.txt on the server; we update.
    let other = fx.checkout("wc2");
    write(&other, "a.txt", "line1\nline2\ntheirs\n");
    svn(&["commit", "-m", "他人"], Path::new(&other));
    svn(&["update"], Path::new(&wc));

    let detail = stash::detail(&fx.env, &wc, &saved.id).await.unwrap();
    assert_eq!((detail.files[0].collides, detail.files[0].collide_reason), (true, Some("base_changed")));
    assert!(detail.files[0].current_stats.is_none());

    let r = stash::apply(&fx.env, &wc, &saved.id, &[], &none_choices(), true, None).await.unwrap();
    assert_eq!((r.restored, r.kept, r.dropped, r.remaining), (0, 1, false, 1));
    assert_eq!(read(&wc, "a.txt"), "line1\nline2\ntheirs\n");

    let r = stash::apply(&fx.env, &wc, &saved.id, &[], &overwrite(&["a.txt"]), true, None).await.unwrap();
    assert_eq!((r.restored, r.dropped), (1, true));
    assert_eq!(read(&wc, "a.txt"), "line1\nmine\n");
    assert!(stash::list(&fx.env, &wc).is_empty());
}

#[tokio::test]
async fn apply_and_delete_removes_only_what_came_back() {
    if !tools_available() {
        return;
    }
    let fx = Fixture::new();
    let cfg = &fx.env.config_dir;
    let wc = fx.seeded("wc", &[("a.txt", "a1\n"), ("b.txt", "b1\n"), ("c.txt", "c1\n")]);
    for f in ["a.txt", "b.txt", "c.txt"] {
        write(&wc, f, "stashed\n");
    }
    changelist::add(cfg, &wc, "g", &s(&["a.txt", "b.txt"])).await.unwrap();
    let saved = stash::save(&fx.env, &wc, "三个", &s(&["a.txt", "b.txt", "c.txt"]), false, None).await.unwrap();
    write(&wc, "b.txt", "newer\n");

    // b.txt stays (kept), the other two come back and leave the stash.
    let r = stash::apply(&fx.env, &wc, &saved.id, &[], &none_choices(), true, None).await.unwrap();
    assert_eq!((r.restored, r.kept, r.failed, r.dropped, r.remaining), (2, 1, 0, false, 1));
    let left = stash::detail(&fx.env, &wc, &saved.id).await.unwrap();
    assert_eq!(left.files.len(), 1);
    assert_eq!(left.files[0].path, "b.txt");
    assert_eq!(left.summary.bytes, "stashed\n".len() as u64);
    assert_eq!(changelist::groups_of(&wc).await.unwrap().get("a.txt").map(String::as_str), Some("g"));
    assert_eq!(read(&wc, "a.txt"), "stashed\n");

    // All back: the stash is gone with its files.
    let dir = snapshot_dir(cfg, &wc, &saved.id).unwrap();
    let r = stash::apply(&fx.env, &wc, &saved.id, &[], &overwrite(&["b.txt"]), true, None).await.unwrap();
    assert!(r.dropped && r.remaining == 0);
    assert!(!dir.exists());
    assert_eq!(read(&wc, "b.txt"), "stashed\n");

    // Not dropped when asked to keep it.
    write(&wc, "c.txt", "again\n");
    let again = stash::save(&fx.env, &wc, "再来", &s(&["c.txt"]), false, None).await.unwrap();
    let r = stash::apply(&fx.env, &wc, &again.id, &[], &none_choices(), false, None).await.unwrap();
    assert!(!r.dropped && r.remaining == 1);
}

#[tokio::test]
async fn stashes_are_not_cleaned_counted_as_snapshots_or_limited_in_size() {
    if !tools_available() {
        return;
    }
    let fx = Fixture::new();
    let cfg = &fx.env.config_dir;
    let wc = fx.seeded("wc", &[("big.bin", "x\n"), ("f.txt", "f\n")]);
    // A file above the snapshot size limit is still stored whole.
    let small = Env { config_dir: cfg.clone(), max_file_bytes: 10 };
    write(&wc, "big.bin", &"0123456789".repeat(10));
    let saved = stash::save(&small, &wc, "大文件", &s(&["big.bin"]), false, None).await.unwrap();
    assert_eq!(read(&wc, "big.bin"), "x\n");
    let detail = stash::detail(&small, &wc, &saved.id).await.unwrap();
    assert_eq!(detail.files[0].size, 100);
    stash::apply(&small, &wc, &saved.id, &[], &none_choices(), false, None).await.unwrap();
    assert_eq!(read(&wc, "big.bin").len(), 100);

    // Make it old and huge on paper: cleanup with any limits leaves it alone.
    let dir = snapshot_dir(cfg, &wc, &saved.id).unwrap();
    let mut manifest = read_manifest(&dir).unwrap();
    manifest.created_at = now_ms() - 400 * 24 * 3600 * 1000;
    manifest.bytes = 10_000_000_000;
    write_manifest(&dir, &manifest).unwrap();
    // Plus an ordinary snapshot that does get cleaned.
    write(&wc, "f.txt", "local\n");
    let revert_id = protect::revert(&fx.env, &wc, &s(&["f.txt"]), false).await.unwrap().unwrap();
    let report = cleanup_wc_dir(&wc_dir(cfg, &wc), 0, 1, now_ms() + 1000);
    assert_eq!(report.removed, 1, "only the ordinary snapshot goes");
    assert!(dir.join("manifest.json").is_file());
    assert!(!snapshot_dir(cfg, &wc, &revert_id).unwrap().exists());
    assert_eq!(cleanup_all(cfg).removed, 0);

    // Usage counts stashes apart; clear-all leaves them.
    protect::revert(&fx.env, &wc, &s(&["big.bin"]), false).await.unwrap();
    let u = usage(cfg);
    assert_eq!((u.total_count, u.stash_count, u.stash_bytes), (1, 1, 10_000_000_000));
    assert_eq!((u.workspaces[0].count, u.workspaces[0].stash_count), (1, 1));
    assert!(u.total_bytes < 1000);
    let cleared = clear_all(cfg).unwrap();
    assert_eq!(cleared.removed, 1);
    let u = usage(cfg);
    assert_eq!((u.total_count, u.stash_count), (0, 1));
    assert_eq!(stash::list(&fx.env, &wc).len(), 1);
}

#[test]
fn utc_fallback_stamp_is_month_day_hour_minute() {
    // 2026-12-19 15:42:00 UTC
    assert_eq!(stash::utc_stamp(1_797_694_920_000), "12-19 15:42");
    assert_eq!(stash::utc_stamp(0), "01-01 00:00");
}

#[tokio::test]
async fn only_files_changed_on_the_server_are_base_changed_after_an_update() {
    if !tools_available() {
        return;
    }
    let fx = Fixture::new();
    let wc = fx.seeded("wc", &[("f4.txt", "f4\n"), ("f5.txt", "f5\n")]);
    write(&wc, "f4.txt", "f4 mine\n");
    write(&wc, "f5.txt", "f5 mine\n");
    let saved = stash::save(&fx.env, &wc, "x", &s(&["f4.txt", "f5.txt"]), false, None).await.unwrap();
    let other = fx.checkout("wc2");
    write(&other, "f4.txt", "f4 theirs\n");
    svn(&["commit", "-m", "他人"], Path::new(&other));
    svn(&["update"], Path::new(&wc));

    let detail = stash::detail(&fx.env, &wc, &saved.id).await.unwrap();
    let by = |p: &str| detail.files.iter().find(|f| f.path == p).unwrap().collide_reason;
    assert_eq!(by("f4.txt"), Some("base_changed"));
    assert_eq!(by("f5.txt"), None);
}
