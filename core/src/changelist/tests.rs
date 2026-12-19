// Change group tests against throw-away repositories. Skipped when svn is not installed.

use std::path::Path;

use super::*;
use crate::snapshot::tests::{code, none, s, svn, tools_available, write, Fixture};
use crate::svn::operations as ops;

fn names(list: &[ChangelistInfo]) -> Vec<(String, u32, bool)> {
    list.iter().map(|g| (g.name.clone(), g.count, g.local_only)).collect()
}

#[tokio::test]
async fn groups_can_be_added_moved_renamed_deleted_and_empty_ones_are_kept_locally() {
    if !tools_available() {
        return;
    }
    let fx = Fixture::new();
    let cfg = &fx.env.config_dir;
    let wc = fx.seeded("wc", &[("a.txt", "a\n"), ("b.txt", "b\n"), ("中文.txt", "中\n"), ("sub/d.txt", "d\n")]);
    write(&wc, "a.txt", "a2\n");
    write(&wc, "b.txt", "b2\n");
    write(&wc, "u.txt", "untracked\n");

    // Directories and untracked files are skipped and reported.
    let r = add(cfg, &wc, "  组A  ", &s(&["a.txt", "sub", "u.txt", "中文.txt"])).await.unwrap();
    assert_eq!(r.name, "组A");
    assert_eq!(r.added, s(&["a.txt", "中文.txt"]));
    assert_eq!(
        r.skipped,
        vec![
            Skipped { path: "sub".into(), reason: "directory" },
            Skipped { path: "u.txt".into(), reason: "unversioned" }
        ]
    );
    assert!(r.moved.is_empty());
    assert_eq!(code(&wc, "u.txt"), "?");
    // 中文.txt is in the group without changes: the group shows it only in `total`.
    let l = list(cfg, &wc).await.unwrap();
    assert_eq!((l[0].name.as_str(), l[0].count, l[0].total), ("组A", 1, 2));

    // A file moves from one group to another; the old group keeps existing when it runs empty.
    let r = add(cfg, &wc, "组B", &s(&["a.txt", "中文.txt"])).await.unwrap();
    assert_eq!(r.moved.len(), 2);
    assert!(r.moved.iter().all(|m| m.from == "组A"));
    let l = list(cfg, &wc).await.unwrap();
    assert_eq!(names(&l), vec![("组B".into(), 1, false), ("组A".into(), 0, true)]);

    // Putting a file into the empty group removes it from the local list; no duplicates.
    add(cfg, &wc, "组A", &s(&["b.txt"])).await.unwrap();
    let l = list(cfg, &wc).await.unwrap();
    assert_eq!(names(&l), vec![("组A".into(), 1, false), ("组B".into(), 1, false)]);
    assert!(load_local(cfg, &wc).is_empty());

    // Empty groups: create, duplicates, name rules.
    assert_eq!(create(cfg, &wc, "  空组  ").await.unwrap(), "空组");
    for taken in ["空组", "组A", " 组B "] {
        let e = create(cfg, &wc, taken).await.unwrap_err();
        assert!(matches!(e, SvnError::DuplicateName(_)), "{taken}: {e:?}");
    }
    assert!(matches!(create(cfg, &wc, "   ").await.unwrap_err(), SvnError::InvalidArguments(_)));
    assert!(matches!(create(cfg, &wc, &"长".repeat(65)).await.unwrap_err(), SvnError::InvalidArguments(_)));
    assert!(create(cfg, &wc, &"长".repeat(64)).await.is_ok());
    // A name that looks like an option still works.
    add(cfg, &wc, "-x", &s(&["a.txt"])).await.unwrap();
    assert!(list(cfg, &wc).await.unwrap().iter().any(|g| g.name == "-x"));
    add(cfg, &wc, "组B", &s(&["a.txt"])).await.unwrap();

    // Rename: files follow, a taken name is refused, an empty group is renamed locally.
    let e = rename(cfg, &wc, "组A", "组B").await.unwrap_err();
    assert!(matches!(e, SvnError::DuplicateName(_)));
    let r = rename(cfg, &wc, "组A", "改名后").await.unwrap();
    assert_eq!((r.name.as_str(), r.moved), ("改名后", 1));
    assert!(svn(&["status"], Path::new(&wc)).contains("Changelist '改名后'"));
    rename(cfg, &wc, "空组", "新空组").await.unwrap();
    let l = list(cfg, &wc).await.unwrap();
    assert!(l.iter().any(|g| g.name == "新空组" && g.local_only) && !l.iter().any(|g| g.name == "空组"));
    assert!(matches!(rename(cfg, &wc, "没有", "x").await.unwrap_err(), SvnError::Refused(_)));

    // Remove keeps the group as an empty one; delete drops it.
    let r = remove(cfg, &wc, &s(&["b.txt", "u.txt"])).await.unwrap();
    assert_eq!(r.removed, s(&["b.txt"]));
    let l = list(cfg, &wc).await.unwrap();
    assert!(l.iter().any(|g| g.name == "改名后" && g.local_only));
    let d = delete(cfg, &wc, "组B").await.unwrap();
    assert_eq!(d.removed, 2);
    let d = delete(cfg, &wc, "改名后").await.unwrap();
    assert_eq!(d.removed, 0);
    assert!(!list(cfg, &wc).await.unwrap().iter().any(|g| g.name == "组B" || g.name == "改名后"));
    assert!(matches!(delete(cfg, &wc, "组B").await.unwrap_err(), SvnError::Refused(_)));
    // Content was never touched.
    assert_eq!(code(&wc, "a.txt"), "M");
}

#[tokio::test]
async fn committing_a_group_takes_only_its_files_and_reports_what_is_left() {
    if !tools_available() {
        return;
    }
    let fx = Fixture::new();
    let cfg = &fx.env.config_dir;
    let wc = fx.seeded("wc", &[("a.txt", "a\n"), ("b.txt", "b\n"), ("c.txt", "c\n"), ("d.txt", "d\n"), ("x.txt", "x\n")]);
    for f in ["a.txt", "b.txt", "c.txt", "d.txt"] {
        write(&wc, f, "changed\n");
    }
    add(cfg, &wc, "g", &s(&["a.txt", "b.txt", "c.txt"])).await.unwrap();

    // The explicit list wins, the group limits it: d.txt is not in the group, so it stays.
    let r = ops::commit_with(&wc, &s(&["a.txt", "d.txt"]), "提交分组", Some("g"), &none(), |_| {}).await.unwrap();
    assert!(r.revision > 0);
    assert_eq!(code(&wc, "a.txt"), "");
    assert_eq!(code(&wc, "d.txt"), "M");
    assert_eq!(code(&wc, "b.txt"), "M");
    assert_eq!(remaining(&wc, "g").await.unwrap(), 2);
    // The committed file left the group.
    let groups = groups_of(&wc).await.unwrap();
    assert!(!groups.contains_key("a.txt") && groups.get("b.txt").map(String::as_str) == Some("g"));

    // Nothing of the list is in the group: svn commits nothing.
    assert!(ops::commit_with(&wc, &s(&["d.txt"]), "nope", Some("g"), &none(), |_| {}).await.is_err());
    // Without a group nothing changes.
    ops::commit_with(&wc, &s(&["d.txt"]), "无分组", None, &none(), |_| {}).await.unwrap();
    assert_eq!(code(&wc, "d.txt"), "");

    // A conflicted file stays in the group: the rest is committed, one is left.
    let other = fx.checkout("wc2");
    write(&other, "c.txt", "from the server\n");
    svn(&["commit", "-m", "他人"], Path::new(&other));
    svn(&["update"], Path::new(&wc));
    assert_eq!(code(&wc, "c.txt"), "C");
    let r = ops::commit_with(&wc, &s(&["b.txt"]), "组里的其余文件", Some("g"), &none(), |_| {}).await.unwrap();
    assert!(r.revision > 0);
    assert_eq!(remaining(&wc, "g").await.unwrap(), 1);
    assert_eq!(code(&wc, "c.txt"), "C");
}

// svn prints the `<changelist>` blocks of `status --xml` in APR hash order, which changes from
// one svn process to the next: the list must come out in the same order every time.
#[tokio::test]
async fn group_order_does_not_depend_on_the_order_svn_prints_them() {
    if !tools_available() {
        return;
    }
    let fx = Fixture::new();
    let cfg = &fx.env.config_dir;
    let wc = fx.seeded("wc", &[("a.txt", "a\n"), ("b.txt", "b\n"), ("c.txt", "c\n"), ("d.txt", "d\n")]);
    for (file, group) in [("a.txt", "丁"), ("b.txt", "乙"), ("c.txt", "甲"), ("d.txt", "丙")] {
        add(cfg, &wc, group, &s(&[file])).await.unwrap();
    }
    let expected: Vec<String> = ["丁", "丙", "乙", "甲"].iter().map(|g| g.to_string()).collect();
    for round in 0..40 {
        let got: Vec<String> = list(cfg, &wc).await.unwrap().into_iter().map(|g| g.name).collect();
        assert_eq!(got, expected, "round {round}");
    }
}
