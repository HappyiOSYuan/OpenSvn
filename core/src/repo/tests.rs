// Tests of the repository browser against throw-away repositories (svnadmin create, file://
// URLs). Skipped when svn / svnadmin are not installed.

use std::path::Path;

use super::{bookmarks, browse, depth, edit, transfer, wccopy};
use crate::snapshot::tests::{code, none, read, s, svn, tools_available, write, Fixture};
use crate::svn::error::{CommandError, ErrorKind};
use crate::svn::executor::SvnError;
use crate::svn::net::{Credentials, NetSession};
use crate::svn::store;

fn err(e: SvnError) -> CommandError {
    CommandError::from(e)
}

fn bob() -> NetSession {
    NetSession::from_credentials(Some(&Credentials { username: "bob".into(), password: String::new(), remember: false }))
}

fn names(list: &[crate::svn::branches::ListEntry]) -> Vec<String> {
    list.iter().map(|e| e.name.clone()).collect()
}

/// A repository with `trunk/` holding a text file, a binary file and a directory, committed as r1.
fn seeded(fx: &Fixture) -> String {
    fx.seeded(
        "seed",
        &[("trunk/readme.txt", "hello\n中文\n"), ("trunk/sub/inner.txt", "inner\n"), ("trunk/data.bin", "bin\0ary")],
    )
}

fn url(fx: &Fixture, path: &str) -> String {
    format!("{}/{path}", fx.url)
}

// ---- bookmarks ----------------------------------------------------------------------

#[tokio::test]
async fn bookmarks_add_rename_hide_remove_and_dedupe() {
    if !tools_available() {
        return;
    }
    let fx = Fixture::new();
    seeded(&fx);
    let dir = fx.env.config_dir.clone();
    assert!(bookmarks::list(&dir).await.is_empty());

    let added = bookmarks::add(&dir, &none(), &url(&fx, "trunk/sub"), None).await.unwrap();
    assert!(!added.existed);
    let b = added.bookmark;
    assert_eq!(b.source, "manual");
    assert_eq!(b.url, fx.url);
    assert_eq!(b.start, "/trunk/sub");
    assert_eq!(b.start_url, url(&fx, "trunk/sub"));
    assert_eq!(b.name, "repo");
    assert!(!b.uuid.is_empty());

    // The same repository again (another path): no second bookmark.
    let again = bookmarks::add(&dir, &none(), &url(&fx, "trunk"), Some("x")).await.unwrap();
    assert!(again.existed);
    assert_eq!(bookmarks::list(&dir).await.len(), 1);

    bookmarks::rename(&dir, &b.id, "  结算中心 ").await.unwrap();
    assert_eq!(bookmarks::list(&dir).await[0].name, "结算中心");
    assert_eq!(err(bookmarks::rename(&dir, &b.id, "  ").await.unwrap_err()).kind, ErrorKind::InvalidName);

    bookmarks::set_hidden(&dir, &b.id, true).await.unwrap();
    assert!(bookmarks::list(&dir).await[0].hidden);
    // Adding a hidden one's repository shows it again.
    let shown = bookmarks::add(&dir, &none(), &url(&fx, "trunk"), None).await.unwrap();
    assert!(shown.existed && !shown.bookmark.hidden);
    assert!(!bookmarks::list(&dir).await[0].hidden);

    // Not a repository.
    let bad = bookmarks::add(&dir, &none(), &url(&fx, "no/such/path"), None).await.unwrap_err();
    assert_eq!(err(bad).kind, ErrorKind::NotFound);
    assert!(bookmarks::add(&dir, &none(), "  ", None).await.is_err());

    bookmarks::remove(&dir, &b.id).await.unwrap();
    assert!(bookmarks::list(&dir).await.is_empty());
    assert_eq!(err(bookmarks::remove(&dir, &b.id).await.unwrap_err()).kind, ErrorKind::NotFound);
}

#[tokio::test]
async fn bookmarks_from_working_copies_are_deduped_by_repository_root() {
    if !tools_available() {
        return;
    }
    let fx = Fixture::new();
    seeded(&fx);
    svn(&["mkdir", "-m", "branch dir", &url(&fx, "branches")], &fx.root);
    svn(&["copy", "-m", "branch", &url(&fx, "trunk"), &url(&fx, "branches/b1")], &fx.root);
    let other = Fixture::new();
    other.seeded("o", &[("trunk/a.txt", "a\n")]);
    let dir = fx.env.config_dir.clone();
    let mk = |name: &str, u: &str| {
        let wc = fx.root.join(name);
        svn(&["checkout", u, wc.to_str().unwrap()], &fx.root);
        wc.to_str().unwrap().to_string()
    };
    let wc_trunk = mk("wc-trunk", &url(&fx, "trunk"));
    let wc_branch = mk("wc-branch", &url(&fx, "branches/b1"));
    let wc_other = mk("wc-other", &url(&other, "trunk"));
    for wc in [&wc_trunk, &wc_branch, &wc_other] {
        store::add_workspace(&dir, wc).await.unwrap();
    }
    // A working copy that is gone does not make a bookmark.
    let gone = mk("wc-gone", &url(&fx, "trunk"));
    store::add_workspace(&dir, &gone).await.unwrap();
    std::fs::remove_dir_all(&gone).unwrap();

    let list = bookmarks::list(&dir).await;
    assert_eq!(list.len(), 2, "{list:?}");
    let a = list.iter().find(|b| b.url == fx.url).unwrap();
    assert_eq!((a.source.as_str(), a.start.as_str(), a.name.as_str()), ("workspace", "/trunk", "repo"));
    assert_eq!(a.workspaces.len(), 2);
    assert!(list.iter().any(|b| b.url == other.url));

    // Rename and hide an automatic one; both survive; it cannot be deleted.
    bookmarks::rename(&dir, &a.id, "电商结算中心").await.unwrap();
    bookmarks::set_hidden(&dir, &a.id, true).await.unwrap();
    let list = bookmarks::list(&dir).await;
    let a = list.iter().find(|b| b.url == fx.url).unwrap();
    assert!(a.hidden && a.name == "电商结算中心");
    assert_eq!(err(bookmarks::remove(&dir, &a.id).await.unwrap_err()).kind, ErrorKind::Other);
    bookmarks::set_hidden(&dir, &a.id, false).await.unwrap();
    assert!(!bookmarks::list(&dir).await.iter().find(|b| b.url == fx.url).unwrap().hidden);

    // A manual bookmark of the same repository takes the place of the automatic one.
    let added = bookmarks::add(&dir, &none(), &url(&fx, "trunk"), None).await.unwrap();
    assert!(added.existed);
    let manual_only = Fixture::new();
    seeded(&manual_only);
    bookmarks::add(&dir, &none(), &url(&manual_only, "trunk"), Some("手动")).await.unwrap();
    let list = bookmarks::list(&dir).await;
    assert_eq!(list.len(), 3);
    assert_eq!(list[0].source, "manual");
}

// ---- reading ------------------------------------------------------------------------

#[tokio::test]
async fn list_info_props_at_head_and_at_an_old_revision() {
    if !tools_available() {
        return;
    }
    let fx = Fixture::new();
    let wc = seeded(&fx);
    let wcp = Path::new(&wc);
    // r2: a new file, a property on trunk, a lock; r3: the file goes.
    write(&wc, "trunk/later.txt", "later\n");
    svn(&["add", "trunk/later.txt"], wcp);
    svn(&["propset", "svn:ignore", "*.tmp", "trunk"], wcp);
    svn(&["commit", "-m", "r2 later"], wcp);
    svn(&["delete", "trunk/data.bin"], wcp);
    svn(&["commit", "-m", "r3 gone"], wcp);
    svn(&["lock", "-m", "mine", "trunk/readme.txt"], wcp);

    let head = browse::list(&none(), &url(&fx, "trunk"), None).await.unwrap();
    assert_eq!(names(&head), ["later.txt", "readme.txt", "sub"]);
    let readme = head.iter().find(|e| e.name == "readme.txt").unwrap();
    assert_eq!((readme.kind.as_str(), readme.size, readme.rev), ("file", Some(13), 1));
    assert_eq!(readme.lock.as_ref().map(|l| (l.owner.is_empty(), l.comment.as_deref())), Some((false, Some("mine"))));
    assert!(head.iter().find(|e| e.name == "sub").unwrap().size.is_none());

    let old = browse::list(&none(), &url(&fx, "trunk"), Some(1)).await.unwrap();
    assert_eq!(names(&old), ["data.bin", "readme.txt", "sub"]);
    assert!(old.iter().all(|e| e.lock.is_none() || e.name != "later.txt"));
    assert_eq!(err(browse::list(&none(), &url(&fx, "trunk"), Some(99)).await.unwrap_err()).kind, ErrorKind::NotFound);

    let info = browse::info(&none(), &url(&fx, "trunk/readme.txt"), None).await.unwrap();
    assert_eq!((info.kind.as_str(), info.size, info.last_changed_revision), ("file", Some(13), Some(1)));
    assert_eq!(info.root, fx.url);
    assert!(info.lock.is_some() && !info.uuid.is_empty());
    assert_eq!(info.relative_url, "^/trunk/readme.txt");
    let dir_info = browse::info(&none(), &url(&fx, "trunk"), Some(1)).await.unwrap();
    assert_eq!((dir_info.kind.as_str(), dir_info.revision, dir_info.last_changed_revision), ("dir", 1, Some(1)));

    let props = browse::props(&none(), &url(&fx, "trunk"), None).await.unwrap();
    assert_eq!(props.len(), 1);
    assert_eq!((props[0].name.as_str(), props[0].value.trim()), ("svn:ignore", "*.tmp"));
    assert!(browse::props(&none(), &url(&fx, "trunk"), Some(1)).await.unwrap().is_empty());
}

#[tokio::test]
async fn cat_text_binary_image_and_truncation() {
    if !tools_available() {
        return;
    }
    let fx = Fixture::new();
    let wc = seeded(&fx);
    let wcp = Path::new(&wc);
    let png: Vec<u8> = vec![0x89, b'P', b'N', b'G', 0, 1, 2, 3];
    std::fs::write(wcp.join("trunk/logo.png"), &png).unwrap();
    std::fs::write(wcp.join("trunk/no-ext"), "plain text\n").unwrap();
    std::fs::write(wcp.join("trunk/big.txt"), "0123456789\n".repeat(1000)).unwrap();
    std::fs::write(wcp.join("trunk/zh.txt"), "汉字".repeat(100)).unwrap();
    std::fs::write(wcp.join("trunk/gbk.txt"), [0xB9u8, 0xFA, 0xB9, 0xFA, 0xCA, 0xC7]).unwrap();
    svn(&["add", "trunk/logo.png", "trunk/no-ext", "trunk/big.txt", "trunk/zh.txt", "trunk/gbk.txt"], wcp);
    svn(&["propset", "svn:mime-type", "application/octet-stream", "trunk/data.bin"], wcp);
    svn(&["commit", "-m", "files"], wcp);

    let text = browse::cat(&none(), &url(&fx, "trunk/readme.txt"), None, 1024).await.unwrap();
    assert_eq!((text.kind.as_str(), text.truncated, text.size), ("text", false, Some(13)));
    assert_eq!(text.text.as_deref(), Some("hello\n中文\n"));
    assert_eq!(text.bytes_read, 13);

    let bin = browse::cat(&none(), &url(&fx, "trunk/data.bin"), None, 1024).await.unwrap();
    assert_eq!(bin.kind, "binary");
    assert!(bin.text.is_none() && bin.base64.is_none());
    assert_eq!(bin.mime.as_deref(), Some("application/octet-stream"));

    let img = browse::cat(&none(), &url(&fx, "trunk/logo.png"), None, 1024).await.unwrap();
    assert_eq!((img.kind.as_str(), img.mime.as_deref()), ("image", Some("image/png")));
    assert_eq!(img.base64.as_deref(), Some("iVBORwABAgM="));
    let cut_img = browse::cat(&none(), &url(&fx, "trunk/logo.png"), None, 4).await.unwrap();
    assert!(cut_img.truncated && cut_img.base64.is_none() && cut_img.size == Some(8));

    let plain = browse::cat(&none(), &url(&fx, "trunk/no-ext"), None, 1024).await.unwrap();
    assert_eq!(plain.kind, "text");

    // 11000 bytes, 1000 read: cut, the real size still reported.
    let big = browse::cat(&none(), &url(&fx, "trunk/big.txt"), None, 1000).await.unwrap();
    assert!(big.truncated);
    assert_eq!((big.bytes_read, big.size, big.kind.as_str()), (1000, Some(11000), "text"));
    assert_eq!(big.text.as_ref().map(|t| t.len()), Some(1000));
    // A multi-byte character cut in the middle is still text.
    let zh = browse::cat(&none(), &url(&fx, "trunk/zh.txt"), None, 10).await.unwrap();
    assert!(zh.truncated);
    assert_eq!(zh.kind, "text");
    // Not UTF-8 and no text mime type: text (lossy), unless svn marked it as binary.
    let gbk = browse::cat(&none(), &url(&fx, "trunk/gbk.txt"), None, 1024).await.unwrap();
    assert!(gbk.kind == "text" || gbk.kind == "binary");
    // At an old revision the file is not there yet.
    assert!(browse::cat(&none(), &url(&fx, "trunk/logo.png"), Some(1), 10).await.is_err());
    assert_eq!(browse::cat(&none(), &url(&fx, "trunk/readme.txt"), Some(1), 100).await.unwrap().bytes_read, 13);
}

#[tokio::test]
async fn log_pages_and_blame_by_url() {
    if !tools_available() {
        return;
    }
    let fx = Fixture::new();
    let wc = seeded(&fx);
    let wcp = Path::new(&wc);
    for i in 2..=5 {
        write(&wc, "trunk/readme.txt", &format!("hello\n中文\nline {i}\n"));
        svn(&["commit", "-m", &format!("edit {i}")], wcp);
    }
    let page1 = browse::log(&none(), &url(&fx, "trunk/readme.txt"), None, 3, None).await.unwrap();
    assert_eq!(page1.iter().map(|e| e.revision).collect::<Vec<_>>(), [5, 4, 3]);
    let page2 = browse::log(&none(), &url(&fx, "trunk/readme.txt"), None, 3, Some(3)).await.unwrap();
    assert_eq!(page2.iter().map(|e| e.revision).collect::<Vec<_>>(), [2, 1]);
    assert!(browse::log(&none(), &url(&fx, "trunk/readme.txt"), None, 3, Some(1)).await.unwrap().is_empty());
    // Looking at r3: history up to r3 only.
    let at3 = browse::log(&none(), &url(&fx, "trunk/readme.txt"), Some(3), 10, None).await.unwrap();
    assert_eq!(at3.iter().map(|e| e.revision).collect::<Vec<_>>(), [3, 2, 1]);
    assert_eq!(at3[0].message, "edit 3");

    let blame = browse::blame(&none(), &url(&fx, "trunk/readme.txt"), None).await.unwrap();
    assert_eq!(blame.len(), 3);
    assert_eq!((blame[0].revision, blame[2].revision), (Some(1), Some(5)));
    assert_eq!(blame[2].text, "line 5");
    let old = browse::blame(&none(), &url(&fx, "trunk/readme.txt"), Some(3)).await.unwrap();
    assert_eq!(old[2].revision, Some(3));
    assert_eq!(err(browse::blame(&none(), &url(&fx, "trunk/data.bin"), None).await.unwrap_err()).kind, ErrorKind::Binary);
}

// ---- changing the server ------------------------------------------------------------

#[tokio::test]
async fn mkdir_move_copy_delete_and_restore() {
    if !tools_available() {
        return;
    }
    let fx = Fixture::new();
    seeded(&fx);
    let net = none();

    // mkdir
    let made = edit::mkdir(&net, &url(&fx, "trunk/docs"), "新建目录 docs", false).await.unwrap();
    assert_eq!(made.revision, 2);
    assert_eq!(err(edit::mkdir(&net, &url(&fx, "trunk/docs"), "again", false).await.unwrap_err()).kind, ErrorKind::TargetExists);
    assert_eq!(err(edit::mkdir(&net, &url(&fx, "trunk/a:b"), "bad", false).await.unwrap_err()).kind, ErrorKind::InvalidName);
    assert_eq!(err(edit::mkdir(&net, &url(&fx, "trunk/x/y"), "no parent", false).await.unwrap_err()).kind, ErrorKind::NotFound);
    edit::mkdir(&net, &url(&fx, "trunk/x/y"), "with parents", true).await.unwrap();
    assert!(err(edit::mkdir(&net, &url(&fx, "trunk/e"), "  ", false).await.unwrap_err()).message.contains("说明"));
    // The message (with a newline and quotes) arrives as written.
    let log = browse::log(&net, &url(&fx, "trunk"), None, 5, None).await.unwrap();
    assert_eq!(log[0].message, "with parents");
    edit::mkdir(&net, &url(&fx, "trunk/multi"), "第一行\n\"第二行\"", false).await.unwrap();
    assert_eq!(browse::log(&net, &url(&fx, "trunk"), None, 1, None).await.unwrap()[0].message, "第一行\n\"第二行\"");

    // rename: new name must be free, and svn would otherwise move it into the directory
    let renamed = edit::mv(&net, &s(&[&url(&fx, "trunk/readme.txt")]), &url(&fx, "trunk/README.md"), false, "改名").await.unwrap();
    assert_eq!(renamed.urls, [url(&fx, "trunk/README.md")]);
    let kids = names(&browse::list(&net, &url(&fx, "trunk"), None).await.unwrap());
    assert!(kids.contains(&"README.md".to_string()) && !kids.contains(&"readme.txt".to_string()));
    assert_eq!(
        err(edit::mv(&net, &s(&[&url(&fx, "trunk/README.md")]), &url(&fx, "trunk/docs"), false, "clash").await.unwrap_err()).kind,
        ErrorKind::TargetExists
    );
    assert!(edit::mv(&net, &s(&[&url(&fx, "trunk/README.md")]), &url(&fx, "trunk/README.md"), false, "same").await.is_err());
    assert!(edit::mv(&net, &s(&[&url(&fx, "trunk/sub")]), &url(&fx, "trunk/sub/inner.txt"), false, "self").await.is_err());
    // history follows a move
    let hist = browse::log(&net, &url(&fx, "trunk/README.md"), None, 10, None).await.unwrap();
    assert!(hist.len() >= 2);

    // move several into a directory: one commit
    let before = browse::info(&net, &fx.url, None).await.unwrap().revision;
    let moved = edit::mv(&net, &s(&[&url(&fx, "trunk/README.md"), &url(&fx, "trunk/data.bin")]), &url(&fx, "trunk/docs"), true, "移动两项").await.unwrap();
    assert_eq!(moved.revision, before + 1);
    assert_eq!(names(&browse::list(&net, &url(&fx, "trunk/docs"), None).await.unwrap()), ["README.md", "data.bin"]);
    assert_eq!(
        err(edit::mv(&net, &s(&[&url(&fx, "trunk/docs/README.md")]), &url(&fx, "trunk/docs"), true, "same dir").await.unwrap_err()).kind,
        ErrorKind::Other
    );
    assert_eq!(
        err(edit::mv(&net, &s(&[&url(&fx, "trunk/sub")]), &url(&fx, "trunk/nodir"), true, "no dir").await.unwrap_err()).kind,
        ErrorKind::NotFound
    );
    assert_eq!(
        err(edit::mv(&net, &s(&[&url(&fx, "trunk/docs")]), &url(&fx, "trunk/docs/deeper"), true, "into itself").await.unwrap_err()).kind,
        ErrorKind::Other
    );

    // copy, branch, tag
    svn(&["mkdir", "-m", "dirs", &url(&fx, "branches"), &url(&fx, "tags")], &fx.root);
    let branch = edit::copy(&net, &s(&[&url(&fx, "trunk")]), None, &url(&fx, "branches/feature-1"), false, "branch", "创建分支 feature-1", false).await.unwrap();
    assert_eq!(
        names(&browse::list(&net, &url(&fx, "branches/feature-1"), None).await.unwrap()),
        names(&browse::list(&net, &url(&fx, "trunk"), None).await.unwrap())
    );
    assert_eq!(
        err(edit::copy(&net, &s(&[&url(&fx, "trunk")]), None, &url(&fx, "branches/feature-1"), false, "branch", "dup", false).await.unwrap_err()).kind,
        ErrorKind::TargetExists
    );
    assert_eq!(
        err(edit::copy(&net, &s(&[&url(&fx, "trunk")]), None, &url(&fx, "tags/v 1"), false, "tag", "space", false).await.unwrap_err()).kind,
        ErrorKind::InvalidName
    );
    // A plain copy may have a space in its name, and a missing parent needs --parents.
    edit::copy(&net, &s(&[&url(&fx, "trunk/docs/README.md")]), None, &url(&fx, "trunk/docs/README copy.md"), false, "copy", "复制", false).await.unwrap();
    assert_eq!(
        err(edit::copy(&net, &s(&[&url(&fx, "trunk/sub")]), None, &url(&fx, "tags/r1/sub"), false, "copy", "no parents", false).await.unwrap_err()).kind,
        ErrorKind::NotFound
    );
    edit::copy(&net, &s(&[&url(&fx, "trunk/sub")]), None, &url(&fx, "tags/r1/sub"), false, "copy", "parents", true).await.unwrap();
    // copy from an old revision: r1 had readme.txt
    let from_old = edit::copy(&net, &s(&[&url(&fx, "trunk")]), Some(1), &url(&fx, "tags/at-r1"), false, "tag", "标签 r1", false).await.unwrap();
    assert!(names(&browse::list(&net, &url(&fx, "tags/at-r1"), None).await.unwrap()).contains(&"readme.txt".to_string()));
    assert!(from_old.revision > branch.revision);
    // several into a directory
    edit::copy(&net, &s(&[&url(&fx, "trunk/sub"), &url(&fx, "trunk/x")]), None, &url(&fx, "tags"), true, "copy", "两项", false).await.unwrap();
    assert!(names(&browse::list(&net, &url(&fx, "tags"), None).await.unwrap()).contains(&"x".to_string()));

    // delete several, then restore one
    let gone = edit::delete(&net, &s(&[&url(&fx, "trunk/sub"), &url(&fx, "trunk/multi")]), "删除 2 项").await.unwrap();
    let kids = names(&browse::list(&net, &url(&fx, "trunk"), None).await.unwrap());
    assert!(!kids.contains(&"sub".to_string()) && !kids.contains(&"multi".to_string()));
    let back = edit::restore_deleted(&net, &url(&fx, "trunk/sub"), gone.revision, None).await.unwrap();
    assert_eq!(back.revision, gone.revision + 1);
    assert_eq!(names(&browse::list(&net, &url(&fx, "trunk/sub"), None).await.unwrap()), ["inner.txt"]);
    assert_eq!(browse::log(&net, &url(&fx, "trunk/sub"), None, 1, None).await.unwrap()[0].message, "恢复 sub");
    // Restoring something that is back already is refused; so is a missing path.
    assert_eq!(err(edit::restore_deleted(&net, &url(&fx, "trunk/sub"), gone.revision, None).await.unwrap_err()).kind, ErrorKind::TargetExists);
    assert_eq!(err(edit::restore_deleted(&net, &url(&fx, "trunk/never"), gone.revision, None).await.unwrap_err()).kind, ErrorKind::NotFound);
    assert_eq!(err(edit::delete(&net, &s(&[&url(&fx, "trunk/never")]), "x").await.unwrap_err()).kind, ErrorKind::NotFound);
    assert!(edit::delete(&net, &[], "x").await.is_err());
}

#[tokio::test]
async fn a_change_that_lost_the_race_is_reported_not_swallowed() {
    if !tools_available() {
        return;
    }
    let fx = Fixture::new();
    let wc = seeded(&fx);
    let net = none();
    // The browser read the level; then somebody else deleted a file and created another.
    svn(&["delete", "-m", "other user deletes", &url(&fx, "trunk/readme.txt")], Path::new(&wc));
    svn(&["mkdir", "-m", "other user creates", &url(&fx, "trunk/taken")], Path::new(&wc));
    assert_eq!(
        err(edit::mv(&net, &s(&[&url(&fx, "trunk/readme.txt")]), &url(&fx, "trunk/new.txt"), false, "x").await.unwrap_err()).kind,
        ErrorKind::NotFound
    );
    assert_eq!(err(edit::mkdir(&net, &url(&fx, "trunk/taken"), "x", false).await.unwrap_err()).kind, ErrorKind::TargetExists);
    // svn's own out-of-date codes keep their kind.
    for code in ["E160028", "E155011", "E170004"] {
        let text = format!("svn: {code}: Commit failed (details follow):\nsvn: {code}: File '/trunk/a' is out of date\n");
        let mapped = super::map_edit_error(SvnError::CommandFailed(text));
        assert_eq!(err(mapped).kind, ErrorKind::OutOfDate, "{code}");
    }
    // The server's refusals are classified like any commit's.
    let authz = "svn: E170001: Commit failed (details follow):\nsvn: E170001: Authorization failed\n";
    assert_eq!(err(super::map_edit_error(SvnError::CommandFailed(authz.into()))).kind, ErrorKind::AuthzDenied);
}

#[cfg(unix)]
#[tokio::test]
async fn a_pre_commit_hook_refusal_has_its_own_kind_and_output() {
    use std::os::unix::fs::PermissionsExt;
    if !tools_available() {
        return;
    }
    let fx = Fixture::new();
    seeded(&fx);
    let hook = fx.root.join("repo/hooks/pre-commit");
    std::fs::write(&hook, "#!/bin/sh\necho 'message must start with a ticket id' >&2\nexit 1\n").unwrap();
    std::fs::set_permissions(&hook, std::fs::Permissions::from_mode(0o755)).unwrap();
    let e = err(edit::mkdir(&none(), &url(&fx, "trunk/blocked"), "no ticket", false).await.unwrap_err());
    assert_eq!(e.kind, ErrorKind::HookRejected);
    assert!(e.hook_output.as_deref().is_some_and(|o| o.contains("ticket id")));
    // Nothing was created.
    assert!(!browse::exists(&none(), &url(&fx, "trunk/blocked"), None).await.unwrap());
}

#[tokio::test]
async fn lock_unlock_and_steal_on_the_server() {
    if !tools_available() {
        return;
    }
    let fx = Fixture::new();
    seeded(&fx);
    let file = url(&fx, "trunk/readme.txt");
    let locked = edit::lock(&bob(), &file, "改结算单格式，先别动", false).await.unwrap();
    let lock = locked.lock.unwrap();
    assert_eq!((lock.owner.as_str(), lock.comment.as_deref()), ("bob", Some("改结算单格式，先别动")));
    assert_eq!(browse::list(&none(), &url(&fx, "trunk"), None).await.unwrap().iter().find(|e| e.name == "readme.txt").unwrap().lock.as_ref().map(|l| l.owner.clone()), Some("bob".into()));

    // Someone else cannot lock it, and is told who has it.
    let denied = err(edit::lock(&none(), &file, "me too", false).await.unwrap_err());
    assert_eq!(denied.kind, ErrorKind::LockedByOther);
    let json = serde_json::to_value(&denied).unwrap();
    assert_eq!((json["owner"].as_str(), json["comment"].as_str()), (Some("bob"), Some("改结算单格式，先别动")));

    // Stealing works and the new owner shows.
    let stolen = edit::lock(&none(), &file, "我来改", true).await.unwrap().lock.unwrap();
    assert_ne!(stolen.owner, "bob");
    assert_eq!(stolen.comment.as_deref(), Some("我来改"));
    // The owner releases it.
    let freed = edit::unlock(&none(), &file, false).await.unwrap();
    assert!(freed.lock.is_none());
    // Unlocking what is not locked is an error of its own.
    let nolock = err(edit::unlock(&none(), &file, false).await.unwrap_err());
    assert_eq!(nolock.kind, ErrorKind::LockLost, "{nolock:?}");
    // Break somebody's lock with force.
    edit::lock(&bob(), &file, "", false).await.unwrap();
    assert!(edit::unlock(&none(), &file, true).await.unwrap().lock.is_none());
}

// ---- checkout depth -------------------------------------------------------------------

fn depth_repo(fx: &Fixture) {
    fx.seeded(
        "seed",
        &[("top.txt", "top\n"), ("a/a1.txt", "a1\n"), ("a/deep/a2.txt", "a2\n"), ("b/b1.txt", "b1\n"), ("c/c1.txt", "c1\n")],
    );
}

fn tree(root: &Path) -> Vec<String> {
    fn go(dir: &Path, base: &Path, out: &mut Vec<String>) {
        for e in std::fs::read_dir(dir).unwrap().flatten() {
            let name = e.file_name().to_string_lossy().into_owned();
            if name == ".svn" {
                continue;
            }
            let rel = e.path().strip_prefix(base).unwrap().to_string_lossy().replace('\\', "/");
            out.push(rel);
            if e.path().is_dir() {
                go(&e.path(), base, out);
            }
        }
    }
    let mut out = Vec::new();
    go(root, root, &mut out);
    out.sort();
    out
}

#[tokio::test]
async fn checkout_depths_and_a_chosen_revision() {
    if !tools_available() {
        return;
    }
    let fx = Fixture::new();
    depth_repo(&fx);
    let seed = fx.root.join("seed");
    write(seed.to_str().unwrap(), "top.txt", "top 2\n");
    svn(&["commit", "-m", "r2"], &seed);
    for (name, want) in [
        ("infinity", vec!["a", "a/a1.txt", "a/deep", "a/deep/a2.txt", "b", "b/b1.txt", "c", "c/c1.txt", "top.txt"]),
        ("immediates", vec!["a", "b", "c", "top.txt"]),
        ("files", vec!["top.txt"]),
        ("empty", vec![]),
    ] {
        let dest = fx.root.join(format!("co-{name}"));
        let result = crate::svn::operations::checkout_with_depth(&fx.url, dest.to_str().unwrap(), None, Some(name), &none(), None, |_, _| {})
            .await
            .unwrap();
        assert_eq!(result.revision, 2);
        assert_eq!(tree(&dest), want, "depth {name}");
    }
    let old = fx.root.join("co-r1");
    let result = crate::svn::operations::checkout_with_depth(&fx.url, old.to_str().unwrap(), Some(1), Some("files"), &none(), None, |_, _| {}).await.unwrap();
    assert_eq!(result.revision, 1);
    assert_eq!(std::fs::read_to_string(old.join("top.txt")).unwrap(), "top\n");
    let bad = crate::svn::operations::checkout_with_depth(&fx.url, fx.root.join("co-bad").to_str().unwrap(), None, Some("deep"), &none(), None, |_, _| {}).await;
    assert!(bad.is_err());
}

#[tokio::test]
async fn exclude_and_get_back_with_a_depth_and_listing_shows_excluded_directories() {
    if !tools_available() {
        return;
    }
    let fx = Fixture::new();
    depth_repo(&fx);
    let wc = fx.checkout("wc");
    let net = none();
    let mut lines = 0;

    // Local changes block an exclusion: modified, new file, untracked file.
    write(&wc, "a/a1.txt", "changed\n");
    let e = err(depth::set_depth(&wc, "a", "exclude", &net, None, |_| {}).await.unwrap_err());
    assert_eq!(e.kind, ErrorKind::HasLocalChanges);
    let json = serde_json::to_value(&e).unwrap();
    assert_eq!(json["items"][0]["path"], "a/a1.txt");
    assert_eq!(json["items"][0]["status"], "modified");
    assert!(Path::new(&wc).join("a/a1.txt").exists());
    svn(&["revert", "a/a1.txt"], Path::new(&wc));
    write(&wc, "a/loose.txt", "x\n");
    assert_eq!(err(depth::set_depth(&wc, "a", "exclude", &net, None, |_| {}).await.unwrap_err()).kind, ErrorKind::HasLocalChanges);
    std::fs::remove_file(Path::new(&wc).join("a/loose.txt")).unwrap();
    assert!(depth::set_depth(&wc, ".", "exclude", &net, None, |_| {}).await.is_err());

    // A clean directory goes; the server keeps it.
    let result = depth::set_depth(&wc, "a", "exclude", &net, None, |_| lines += 1).await.unwrap();
    assert_eq!(result.depth, "exclude");
    assert!(!Path::new(&wc).join("a").exists());
    assert!(browse::exists(&net, &url(&fx, "a"), None).await.unwrap());

    // wc_list_dir style listing: the excluded directory is there, marked.
    let items = crate::files::list::list_dir(&wc, ".", false, None).await.unwrap();
    let a = items.iter().find(|i| i.name == "a").expect("excluded directory listed");
    assert_eq!((a.status.as_str(), a.kind.as_str(), a.depth.as_deref()), ("excluded", "dir", Some("exclude")));
    assert!(a.revision.is_none() && !Path::new(&wc).join("a").exists());
    let b = items.iter().find(|i| i.name == "b").unwrap();
    assert_eq!((b.status.as_str(), b.depth.as_deref()), ("normal", Some("infinity")));
    assert_eq!(items.iter().find(|i| i.name == "top.txt").unwrap().depth, None);
    assert_eq!(code(&wc, "a"), "");

    // Get it back with only its files, then everything.
    let got = depth::set_depth(&wc, "a", "files", &net, None, |_| {}).await.unwrap();
    assert_eq!(got.depth, "files");
    assert_eq!(tree(&Path::new(&wc).join("a")), ["a1.txt"]);
    let items = crate::files::list::list_dir(&wc, ".", false, None).await.unwrap();
    assert_eq!(items.iter().find(|i| i.name == "a").unwrap().depth.as_deref(), Some("files"));
    let got = depth::set_depth(&wc, "a", "immediates", &net, None, |_| {}).await.unwrap();
    assert_eq!(got.depth, "immediates");
    assert_eq!(tree(&Path::new(&wc).join("a")), ["a1.txt", "deep"]);
    depth::set_depth(&wc, "a", "infinity", &net, None, |_| {}).await.unwrap();
    assert_eq!(tree(&Path::new(&wc).join("a")), ["a1.txt", "deep", "deep/a2.txt"]);
    assert_eq!(err(depth::set_depth(&wc, "a", "everything", &net, None, |_| {}).await.unwrap_err()).kind, ErrorKind::Other);
    assert_eq!(err(depth::set_depth(&wc, "nope", "infinity", &net, None, |_| {}).await.unwrap_err()).kind, ErrorKind::NotFound);
    assert!(lines > 0);

    // A file can be excluded too; an empty-depth subdirectory (immediates checkout) lists as a directory.
    depth::set_depth(&wc, "top.txt", "exclude", &net, None, |_| {}).await.unwrap();
    let items = crate::files::list::list_dir(&wc, ".", false, None).await.unwrap();
    let top = items.iter().find(|i| i.name == "top.txt").unwrap();
    assert_eq!((top.status.as_str(), top.kind.as_str()), ("excluded", "file"));
}

// ---- import / export ------------------------------------------------------------------

#[test]
fn fnmatch_follows_the_shell_rules() {
    for (pattern, name, want) in [
        ("*.o", "a.o", true),
        ("*.o", "a.obj", false),
        ("*.so.[0-9]*", "lib.so.1", true),
        ("*.so.[0-9]*", "lib.so.x", false),
        ("[Tt]humbs.db", "thumbs.db", true),
        ("[Tt]humbs.db", "Thumbs.db", true),
        ("[Tt]humbs.db", "xhumbs.db", false),
        ("#*#", "#a#", true),
        (".#*", ".#lock", true),
        ("*~", "a.txt~", true),
        ("?.c", "a.c", true),
        ("?.c", "ab.c", false),
        ("[!a-c]x", "dx", true),
        ("[!a-c]x", "bx", false),
        ("a\\*b", "a*b", true),
        ("a\\*b", "axb", false),
        (".*.swp", ".a.swp", true),
        ("*", "", true),
        ("[", "[", true),
    ] {
        assert_eq!(transfer::fnmatch(pattern, name), want, "{pattern} vs {name}");
    }
}

#[test]
fn global_ignores_come_from_the_config_or_the_defaults() {
    let config = "[auth]\nstore-passwords = no\n\n[miscellany]\n# comment\nglobal-ignores = *.log\n  build tmp*\n\t*.bak\nuse-commit-times = yes\n";
    assert_eq!(transfer::parse_global_ignores(config).as_deref(), Some("*.log build tmp* *.bak"));
    assert_eq!(transfer::parse_global_ignores("[miscellany]\nuse-commit-times=yes\n"), None);
    assert_eq!(transfer::parse_global_ignores("[other]\nglobal-ignores = x\n"), None);
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("config");
    std::fs::write(&file, config).unwrap();
    let (rules, source) = transfer::global_ignores(Some(&file));
    assert_eq!((rules.len(), source), (4, "config"));
    let (defaults, source) = transfer::global_ignores(Some(&dir.path().join("none")));
    assert_eq!(source, "default");
    assert!(defaults.contains(&".DS_Store".to_string()) && defaults.contains(&"__pycache__".to_string()));
}

fn import_folder(root: &Path) -> std::path::PathBuf {
    let dir = root.join("payment-sdk");
    for (path, text) in [
        ("include/pay.h", "h\n"),
        ("src/pay.c", "c\n"),
        ("src/pay.o", "obj\n"),
        ("build/out.o", "obj\n"),
        ("README.md", "readme\n"),
        (".DS_Store", "ds\n"),
        ("pkg/__pycache__/x.pyc", "pyc\n"),
        ("pkg/__pycache__/y.pyc", "pyc\n"),
        ("pkg/mod.py", "py\n"),
        ("notes~", "backup\n"),
    ] {
        let full = dir.join(path);
        std::fs::create_dir_all(full.parent().unwrap()).unwrap();
        std::fs::write(full, text).unwrap();
    }
    dir
}

#[tokio::test]
async fn import_preview_matches_what_svn_imports() {
    if !tools_available() {
        return;
    }
    let fx = Fixture::new();
    let dir = import_folder(&fx.root);
    let config = transfer::user_config_file();
    let preview = transfer::preview(&dir, config.as_deref(), false).unwrap();
    // The folder's own tree: what was counted is what svn took.
    let msg = "导入 payment-sdk";
    let mut seen = 0;
    let result = transfer::import(&none(), dir.to_str().unwrap(), &url(&fx, "libs/payment-sdk-3.2"), msg, false, None, |_, n| seen = n).await.unwrap();
    assert_eq!(result.revision, 1);
    let listed = svn(&["list", "-R", &url(&fx, "libs/payment-sdk-3.2")], &fx.root);
    let files: Vec<&str> = listed.lines().filter(|l| !l.ends_with('/')).collect();
    assert_eq!(files.len() as u64, preview.files, "{files:?} vs {preview:?}");
    let dirs = listed.lines().filter(|l| l.ends_with('/')).count() as u64;
    assert_eq!(dirs, preview.dirs);
    assert_eq!(result.files, seen);
    assert!(result.files >= preview.files);
    assert_eq!(browse::log(&none(), &url(&fx, "libs"), None, 1, None).await.unwrap()[0].message, msg);
    // svn skipped what the rules say (with the default rules at least these).
    if preview.rules_source == "default" {
        assert_eq!(preview.skipped_files, 6, "{preview:?}");
        for skipped in [".DS_Store", "src/pay.o", "build/out.o", "notes~", "pkg/__pycache__"] {
            assert!(!listed.contains(&format!("/{skipped}")) && !listed.starts_with(skipped) || skipped == "x", "{skipped} in {listed}");
        }
        let rule = |r: &str| preview.skipped.iter().find(|s| s.rule == r).map(|s| s.count);
        assert_eq!(rule("*.o"), Some(2));
        assert_eq!(rule("__pycache__"), Some(2));
        assert_eq!(rule(".DS_Store"), Some(1));
        assert_eq!(rule("*~"), Some(1));
        assert_eq!(preview.files, 4);
        let top: Vec<(&str, u64)> = preview.top.iter().map(|t| (t.name.as_str(), t.files)).collect();
        assert_eq!(top, [("build", 0), ("include", 1), ("pkg", 1), ("src", 1), ("README.md", 1)]);
    }
}

#[tokio::test]
async fn import_preview_with_rules_and_no_ignore() {
    let dir = tempfile::tempdir().unwrap();
    let folder = import_folder(dir.path());
    let rules: Vec<String> = ["*.o", "__pycache__", ".DS_Store"].iter().map(|r| r.to_string()).collect();
    let p = transfer::preview_with(&folder, &rules, "config", false).unwrap();
    assert_eq!((p.files, p.skipped_files, p.dirs), (5, 5, 4));
    assert_eq!(p.skipped.iter().map(|s| (s.rule.as_str(), s.count)).collect::<Vec<_>>(), [("*.o", 2), ("__pycache__", 2), (".DS_Store", 1)]);
    assert_eq!(p.skipped[1].examples, ["pkg/__pycache__"]);
    assert_eq!(p.rules_source, "config");
    // Everything with --no-ignore.
    let all = transfer::preview_with(&folder, &rules, "config", true).unwrap();
    assert!(all.no_ignore && all.skipped.is_empty());
    assert_eq!((all.files, all.skipped_files), (10, 0));
    assert!(all.bytes > 0);
    // A working copy's .svn is never counted.
    std::fs::create_dir_all(folder.join(".svn")).unwrap();
    std::fs::write(folder.join(".svn/wc.db"), "x").unwrap();
    assert_eq!(transfer::preview_with(&folder, &rules, "config", true).unwrap().files, 10);
    assert!(transfer::preview_with(&folder.join("nope"), &rules, "config", false).is_err());
    // One file.
    let one = transfer::preview_with(&folder.join("README.md"), &rules, "config", false).unwrap();
    assert_eq!((one.files, one.top.len()), (1, 1));
}

#[tokio::test]
async fn import_with_no_ignore_takes_the_ignored_files_too() {
    if !tools_available() {
        return;
    }
    let fx = Fixture::new();
    let dir = import_folder(&fx.root);
    let result = transfer::import(&none(), dir.to_str().unwrap(), &url(&fx, "all"), "全部导入", true, None, |_, _| {}).await.unwrap();
    assert_eq!(result.revision, 1);
    let listed = svn(&["list", "-R", &url(&fx, "all")], &fx.root);
    assert!(listed.contains(".DS_Store") && listed.contains("src/pay.o") && listed.contains("pkg/__pycache__/x.pyc"), "{listed}");
    // Importing onto an existing path, a missing folder and an empty message are refused.
    assert_eq!(err(transfer::import(&none(), dir.to_str().unwrap(), &url(&fx, "all"), "again", true, None, |_, _| {}).await.unwrap_err()).kind, ErrorKind::TargetExists);
    assert_eq!(err(transfer::import(&none(), "/no/such/folder", &url(&fx, "z"), "m", false, None, |_, _| {}).await.unwrap_err()).kind, ErrorKind::NotFound);
    assert!(transfer::import(&none(), dir.to_str().unwrap(), &url(&fx, "z"), " ", false, None, |_, _| {}).await.is_err());
}

#[tokio::test]
async fn export_a_directory_a_file_an_old_revision_and_externals() {
    if !tools_available() {
        return;
    }
    let fx = Fixture::new();
    let wc = fx.seeded("seed", &[("trunk/a.txt", "a1\n"), ("trunk/sub/b.txt", "b\n"), ("common/lib.txt", "lib\n")]);
    let wcp = Path::new(&wc);
    write(&wc, "trunk/a.txt", "a2\n");
    svn(&["propset", "svn:externals", &format!("{} vendor", url(&fx, "common")), "trunk"], wcp);
    svn(&["commit", "-m", "r2"], wcp);
    let net = none();
    let mut seen = 0;

    let dest = fx.root.join("out/trunk-r2");
    let result = transfer::export(&net, &url(&fx, "trunk"), None, dest.to_str().unwrap(), false, None, |_, n| seen = n).await.unwrap();
    assert_eq!(result.revision, Some(2));
    assert!(result.files >= 3 && seen == result.files);
    assert_eq!(tree(&dest), ["a.txt", "sub", "sub/b.txt", "vendor", "vendor/lib.txt"]);
    assert_eq!(std::fs::read_to_string(dest.join("a.txt")).unwrap(), "a2\n");
    assert!(!dest.join(".svn").exists());

    let no_ext = fx.root.join("out/trunk-noext");
    transfer::export(&net, &url(&fx, "trunk"), None, no_ext.to_str().unwrap(), true, None, |_, _| {}).await.unwrap();
    assert_eq!(tree(&no_ext), ["a.txt", "sub", "sub/b.txt"]);

    let old = fx.root.join("out/trunk-r1");
    let result = transfer::export(&net, &url(&fx, "trunk"), Some(1), old.to_str().unwrap(), false, None, |_, _| {}).await.unwrap();
    assert_eq!(result.revision, Some(1));
    assert_eq!(std::fs::read_to_string(old.join("a.txt")).unwrap(), "a1\n");
    assert!(!old.join("vendor").exists());

    // One file; into an empty directory that exists already.
    let file = fx.root.join("out/a-copy.txt");
    transfer::export(&net, &url(&fx, "trunk/a.txt"), Some(1), file.to_str().unwrap(), false, None, |_, _| {}).await.unwrap();
    assert_eq!(std::fs::read_to_string(&file).unwrap(), "a1\n");
    let empty = fx.root.join("out/empty");
    std::fs::create_dir_all(&empty).unwrap();
    transfer::export(&net, &url(&fx, "trunk/sub"), None, empty.to_str().unwrap(), false, None, |_, _| {}).await.unwrap();
    assert_eq!(tree(&empty), ["b.txt"]);

    // Not over what is there.
    assert_eq!(err(transfer::export(&net, &url(&fx, "trunk"), None, dest.to_str().unwrap(), false, None, |_, _| {}).await.unwrap_err()).kind, ErrorKind::DestNotEmpty);
    assert_eq!(err(transfer::export(&net, &url(&fx, "trunk/a.txt"), None, file.to_str().unwrap(), false, None, |_, _| {}).await.unwrap_err()).kind, ErrorKind::TargetExists);
    assert!(transfer::export(&net, &url(&fx, "trunk/none"), None, fx.root.join("out/none").to_str().unwrap(), false, None, |_, _| {}).await.is_err());

    // A working copy path.
    let local = fx.root.join("out/from-wc");
    let result = transfer::export(&net, &format!("{wc}/trunk"), None, local.to_str().unwrap(), true, None, |_, _| {}).await.unwrap();
    assert!(result.revision.is_none());
    assert!(local.join("a.txt").exists() && !local.join(".svn").exists());
    assert!(transfer::export(&net, &format!("{wc}/trunk"), Some(1), fx.root.join("out/x").to_str().unwrap(), false, None, |_, _| {}).await.is_err());
}

#[tokio::test]
async fn a_cancelled_export_leaves_nothing_behind() {
    if !tools_available() {
        return;
    }
    let fx = Fixture::new();
    let files: Vec<(String, String)> = (0..200).map(|i| (format!("trunk/f{i}.txt"), "x\n".repeat(50))).collect();
    let refs: Vec<(&str, &str)> = files.iter().map(|(a, b)| (a.as_str(), b.as_str())).collect();
    fx.seeded("seed", &refs);
    let cancel = crate::svn::executor::register_cancel("export-test");
    let dest = fx.root.join("out/cancelled");
    let handle = crate::svn::executor::cancel_op("export-test");
    assert_eq!(handle, 1);
    let result = transfer::export(&none(), &url(&fx, "trunk"), None, dest.to_str().unwrap(), false, Some(&cancel), |_, _| {}).await;
    assert_eq!(err(result.unwrap_err()).kind, ErrorKind::Cancelled);
    assert!(!dest.exists());
}

// ---- copy inside a working copy -----------------------------------------------------------

#[tokio::test]
async fn copy_in_the_working_copy_numbers_taken_names_and_undoes() {
    if !tools_available() {
        return;
    }
    let fx = Fixture::new();
    let wc = fx.seeded("wc", &[("table.txt", "table\n"), ("src/main.c", "int main;\n"), ("loose", "no extension\n")]);
    let wcp = Path::new(&wc);
    write(&wc, "table.txt", "local edit\n");

    let one = wccopy::copy_in_wc(&fx.env, &wc, "table.txt", "tableV2.txt").await.unwrap();
    assert_eq!((one.to.as_str(), one.renamed), ("tableV2.txt", false));
    assert_eq!(code(&wc, "tableV2.txt"), "A");
    assert!(!svn(&["status", "-v", "tableV2.txt"], wcp).is_empty());
    assert_eq!(read(&wc, "tableV2.txt"), "local edit\n");
    let info = svn(&["info", "tableV2.txt"], wcp);
    assert!(info.contains("Copied From URL") || info.contains("Copied From"), "{info}");

    // Same name again: " 2", then " 3". A directory gets the number after its name.
    let two = wccopy::copy_in_wc(&fx.env, &wc, "table.txt", "tableV2.txt").await.unwrap();
    assert_eq!((two.to.as_str(), two.renamed), ("tableV2 2.txt", true));
    let three = wccopy::copy_in_wc(&fx.env, &wc, "table.txt", "tableV2.txt").await.unwrap();
    assert_eq!(three.to, "tableV2 3.txt");
    let dir = wccopy::copy_in_wc(&fx.env, &wc, "src", "src").await.unwrap();
    assert_eq!(dir.to, "src 2");
    assert!(Path::new(&wc).join("src 2/main.c").exists());
    let noext = wccopy::copy_in_wc(&fx.env, &wc, "loose", "loose").await.unwrap();
    assert_eq!(noext.to, "loose 2");
    // Into another directory, with the same name.
    let moved = wccopy::copy_in_wc(&fx.env, &wc, "table.txt", "src/table.txt").await.unwrap();
    assert_eq!(moved.to, "src/table.txt");

    assert_eq!(err(wccopy::copy_in_wc(&fx.env, &wc, "missing.txt", "x.txt").await.unwrap_err()).kind, ErrorKind::NotFound);
    assert_eq!(err(wccopy::copy_in_wc(&fx.env, &wc, "table.txt", "no/dir/x.txt").await.unwrap_err()).kind, ErrorKind::NotFound);
    assert_eq!(err(wccopy::copy_in_wc(&fx.env, &wc, "table.txt", "bad:name.txt").await.unwrap_err()).kind, ErrorKind::InvalidName);
    assert!(wccopy::copy_in_wc(&fx.env, &wc, "src", "src/inner").await.is_err());
    write(&wc, "unversioned.txt", "u\n");
    assert!(wccopy::copy_in_wc(&fx.env, &wc, "unversioned.txt", "u2.txt").await.is_err());

    // The time machine lists the copies and they can be undone.
    let list = crate::snapshot::query::list(&fx.env, &wc);
    let entry = list.iter().find(|e| Some(&e.id) == one.snapshot_id.as_ref()).unwrap();
    assert_eq!((entry.kind.as_str(), entry.undoable), ("copy", true));
    let undone = wccopy::undo_copy_with(&fx.env, &wc, one.snapshot_id.as_ref().unwrap(), |p| {
        if p.is_dir() { std::fs::remove_dir_all(p) } else { std::fs::remove_file(p) }.map_err(|e| e.to_string())
    })
    .await
    .unwrap();
    assert_eq!((undone.restored, undone.failed.len()), (1, 0));
    assert!(!Path::new(&wc).join("tableV2.txt").exists());
    assert_eq!(code(&wc, "tableV2.txt"), "");
    // The original is untouched, and a second undo is refused.
    assert_eq!(read(&wc, "table.txt"), "local edit\n");
    assert!(Path::new(&wc).join("tableV2 2.txt").exists());
    assert!(wccopy::undo_copy_with(&fx.env, &wc, one.snapshot_id.as_ref().unwrap(), |_| Ok(())).await.is_err());
    // A directory copy goes completely.
    wccopy::undo_copy_with(&fx.env, &wc, dir.snapshot_id.as_ref().unwrap(), |p| std::fs::remove_dir_all(p).map_err(|e| e.to_string())).await.unwrap();
    assert!(!Path::new(&wc).join("src 2").exists());
    assert_eq!(code(&wc, "src 2"), "");

    // A committed copy cannot be undone.
    svn(&["commit", "-m", "copies", "tableV2 2.txt"], wcp);
    let failed = wccopy::undo_copy_with(&fx.env, &wc, two.snapshot_id.as_ref().unwrap(), |_| Ok(())).await.unwrap();
    assert_eq!((failed.restored, failed.failed.len()), (0, 1));
    assert!(Path::new(&wc).join("tableV2 2.txt").exists());
    // Another kind of snapshot is not a copy.
    assert!(wccopy::undo_copy_with(&fx.env, &wc, "no-such-id", |_| Ok(())).await.is_err());
}

#[test]
fn numbered_names() {
    assert_eq!(wccopy::numbered("a.txt", 2, false), "a 2.txt");
    assert_eq!(wccopy::numbered("a.tar.gz", 3, false), "a.tar 3.gz");
    assert_eq!(wccopy::numbered(".env", 2, false), ".env 2");
    assert_eq!(wccopy::numbered("src", 2, true), "src 2");
    assert_eq!(wccopy::numbered("v1.2", 2, true), "v1.2 2");
    assert_eq!(wccopy::numbered("noext", 2, false), "noext 2");
}

#[test]
fn base64_and_classification() {
    assert_eq!(super::base64_encode(b""), "");
    assert_eq!(super::base64_encode(b"f"), "Zg==");
    assert_eq!(super::base64_encode(b"fo"), "Zm8=");
    assert_eq!(super::base64_encode(b"foo"), "Zm9v");
    assert_eq!(super::base64_encode(b"foobar"), "Zm9vYmFy");
    use browse::classify_content as c;
    assert_eq!(c(b"hi", false, None, "u/a.txt"), "text");
    assert_eq!(c(b"hi", false, Some("image/png"), "u/a.txt"), "image");
    assert_eq!(c(b"\x89PNG", false, None, "u/LOGO.PNG"), "image");
    assert_eq!(c(b"\x89PNG", false, Some("application/octet-stream"), "u/a.png"), "image");
    assert_eq!(c(b"x", false, Some("text/plain"), "u/a.png"), "text");
    assert_eq!(c(b"a\0b", false, None, "u/a.dat"), "binary");
    assert_eq!(c("汉字".as_bytes(), false, Some("application/octet-stream"), "u/a.dat"), "text");
    assert_eq!(c(&[0xB9, 0xFA, 0xCA], false, Some("application/octet-stream"), "u/a.dat"), "binary");
    assert_eq!(c(&"汉".as_bytes()[..2], true, Some("application/octet-stream"), "u/a.dat"), "text");
    assert_eq!(c(&[0xB9, 0xFA, 0xCA], false, Some("text/plain"), "u/a.txt"), "text");
}

#[tokio::test]
async fn listing_five_thousand_entries_is_quick_enough() {
    if !tools_available() {
        return;
    }
    let fx = Fixture::new();
    let wc = fx.checkout("big");
    for i in 0..5000 {
        std::fs::write(Path::new(&wc).join(format!("file-{i:05}.txt")), format!("{i}\n")).unwrap();
    }
    svn(&["add", "--force", "."], Path::new(&wc));
    svn(&["commit", "-m", "5000 files"], Path::new(&wc));
    let started = std::time::Instant::now();
    let list = browse::list(&none(), &fx.url, None).await.unwrap();
    let took = started.elapsed();
    assert_eq!(list.len(), 5000);
    assert!(list.iter().all(|e| e.size.is_some() && e.rev == 1));
    // About 0.25 s on the development machine (1.1 MB of JSON); the bound is generous for slow disks.
    assert!(serde_json::to_string(&list).unwrap().len() > 1_000_000);
    assert!(took < std::time::Duration::from_secs(10), "{took:?}");
}
