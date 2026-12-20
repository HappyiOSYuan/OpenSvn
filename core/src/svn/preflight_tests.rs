// Update preflight and "update with choices" against throw-away file:// repositories: a second
// working copy makes the server-side changes. Skipped when svn / svnadmin are not installed.
// The trash is a recording closure: nothing reaches the real trash.

use std::collections::BTreeMap;
use std::path::Path;
use std::sync::Mutex;

use super::preflight::{self, classify, parse_status_u, UEntry};
use crate::commands;
use crate::rpc::Ctx;
use crate::snapshot::protect;
use crate::snapshot::restore;
use crate::snapshot::tests::{none, read, svn, tools_available, write, Fixture};

fn commit(wc: &str, message: &str) {
    svn(&["commit", "-m", message], Path::new(wc));
}

fn bytes(wc: &str, file: &str) -> Vec<u8> {
    std::fs::read(Path::new(wc).join(file)).unwrap()
}

fn choices(items: &[(&str, &str)]) -> BTreeMap<String, String> {
    items.iter().map(|(f, c)| (f.to_string(), c.to_string())).collect()
}

/// Every revision `svn status -v` reports for versioned items.
fn revisions(wc: &str) -> Vec<u64> {
    let xml = svn(&["status", "-v", "--xml"], Path::new(wc));
    xml.split("<wc-status").skip(1).filter_map(|p| {
        let tag = p.split('>').next()?;
        tag.split(" revision=\"").nth(1)?.split('"').next()?.parse().ok()
    }).collect()
}

fn conflicted(wc: &str) -> Vec<String> {
    svn(&["status"], Path::new(wc))
        .lines()
        .filter(|l| l.chars().take(7).any(|c| c == 'C'))
        .map(|l| l.chars().skip(8).collect::<String>().trim().to_string())
        .collect()
}

fn prop(wc: &str, name: &str, file: &str) -> String {
    svn(&["propget", name, file], Path::new(wc)).trim().to_string()
}

/// Server (wc `a`) and user (wc `b`) have both changed these, at r1 -> r3 on the server:
/// t.txt text, bin.dat binary, del_local.txt (user deleted, server edited), del_server.txt
/// (user edited, server deleted), prop.txt (both set `k`), nw.txt (both added), plus
/// clean.txt (server only) and ok.txt (user only).
fn scenario() -> (Fixture, String, String) {
    let fx = Fixture::new();
    let a = fx.checkout("a");
    let b = fx.checkout("b");
    write(&a, "t.txt", "l1\nl2\nl3\n");
    write(&a, "bin.dat", "\0\x01\x02");
    write(&a, "del_local.txt", "dl\n");
    write(&a, "del_server.txt", "ds\n");
    write(&a, "prop.txt", "p\n");
    write(&a, "clean.txt", "c\n");
    write(&a, "ok.txt", "o\n");
    svn(&["add", "t.txt", "bin.dat", "del_local.txt", "del_server.txt", "prop.txt", "clean.txt", "ok.txt"], Path::new(&a));
    commit(&a, "初始文件");
    svn(&["update"], Path::new(&b));
    // Server side, two commits.
    write(&a, "t.txt", "l1\nSERVER\nl3\n");
    commit(&a, "改 t 的第二行");
    write(&a, "bin.dat", "\0\x09\x09");
    write(&a, "del_local.txt", "dl-server\n");
    svn(&["rm", "del_server.txt"], Path::new(&a));
    svn(&["propset", "k", "server", "prop.txt"], Path::new(&a));
    write(&a, "clean.txt", "c-server\n");
    write(&a, "nw.txt", "server nw\n");
    svn(&["add", "nw.txt"], Path::new(&a));
    commit(&a, "其余文件\n第二行说明");
    // User side.
    write(&b, "t.txt", "l1\nLOCAL\nl3\nl4\n");
    write(&b, "bin.dat", "\0\x07\x07");
    svn(&["rm", "del_local.txt"], Path::new(&b));
    write(&b, "del_server.txt", "ds-local\n");
    svn(&["propset", "k", "local", "prop.txt"], Path::new(&b));
    write(&b, "nw.txt", "mine nw\n");
    write(&b, "ok.txt", "o-local\n");
    (fx, a, b)
}

const ALL: [&str; 6] = ["t.txt", "bin.dat", "del_local.txt", "del_server.txt", "prop.txt", "nw.txt"];

#[test]
fn classify_covers_the_pairs() {
    let e = |wc: &str, wp: &str, ri: &str, rp: &str| UEntry {
        path: "f".into(),
        wc_item: wc.into(),
        wc_props: wp.into(),
        wc_revision: 1,
        repos_item: ri.into(),
        repos_props: rp.into(),
    };
    assert_eq!(classify(&e("modified", "none", "modified", "none"), false).unwrap().2, "text");
    assert_eq!(classify(&e("deleted", "none", "modified", "none"), false).unwrap().2, "local_delete_server_edit");
    assert_eq!(classify(&e("missing", "none", "modified", "none"), false).unwrap().2, "local_delete_server_edit");
    assert_eq!(classify(&e("modified", "none", "deleted", "none"), false).unwrap().2, "local_edit_server_delete");
    assert_eq!(classify(&e("normal", "modified", "deleted", "none"), false).unwrap().0, "property");
    assert_eq!(classify(&e("normal", "modified", "none", "modified"), false).unwrap().2, "property");
    assert_eq!(classify(&e("unversioned", "none", "added", "none"), false).unwrap().2, "both_added");
    assert!(classify(&e("deleted", "none", "deleted", "none"), false).is_none());
    assert!(classify(&e("normal", "none", "modified", "none"), false).is_none());
    assert!(classify(&e("modified", "none", "none", "none"), false).is_none());
    assert!(classify(&e("normal", "modified", "modified", "none"), false).is_none());
    assert!(classify(&e("normal", "modified", "none", "modified"), true).is_some());
    assert!(classify(&e("modified", "none", "modified", "none"), true).is_none());
}

#[test]
fn status_u_xml_is_parsed() {
    let xml = r#"<status><target path="."><entry path="a b.txt"><wc-status item="modified" revision="4" props="none"><commit revision="4"/></wc-status><repos-status item="modified" props="modified"></repos-status></entry><entry path="n.txt"><wc-status item="unversioned" props="none"></wc-status><repos-status props="none" item="added"></repos-status></entry></target></status>"#;
    let list = parse_status_u(xml).unwrap();
    assert_eq!(list.len(), 2);
    assert_eq!((list[0].path.as_str(), list[0].wc_revision, list[0].repos_props.as_str()), ("a b.txt", 4, "modified"));
    assert_eq!((list[1].wc_item.as_str(), list[1].repos_item.as_str()), ("unversioned", "added"));
}

#[tokio::test]
async fn preflight_lists_the_files_both_sides_changed() {
    if !tools_available() {
        return;
    }
    let (_fx, _a, b) = scenario();
    let before = svn(&["status"], Path::new(&b));
    let result = preflight::preflight(&b, &none()).await.unwrap();
    assert_eq!((result.base, result.target), (1, 3));
    let paths: Vec<&str> = result.files.iter().map(|f| f.path.as_str()).collect();
    assert_eq!(paths, ["bin.dat", "del_local.txt", "del_server.txt", "nw.txt", "prop.txt", "t.txt"]);
    assert!(result.files.iter().all(|f| f.overlap), "same-line edit and the non-text cases overlap");
    assert_eq!(result.other_incoming, 1, "clean.txt is the only other server change");
    let by = |name: &str| result.files.iter().find(|f| f.path == name).unwrap();

    let t = by("t.txt");
    assert_eq!((t.local_status, t.server_action, t.hint, t.tree, t.binary), ("modified", "modified", "text", false, false));
    assert_eq!((t.local_added, t.local_removed), (Some(2), Some(1)));
    assert_eq!(t.incoming.len(), 1);
    assert_eq!((t.incoming[0].revision, t.incoming[0].summary.as_str()), (2, "改 t 的第二行"));
    assert!(!t.incoming[0].author.is_empty() && !t.incoming[0].date.is_empty());
    assert_eq!(t.choices, ["local", "server", "later"]);

    let bin = by("bin.dat");
    assert_eq!((bin.hint, bin.binary, bin.local_added), ("binary", true, None));
    assert_eq!((bin.incoming.len(), bin.incoming[0].revision, bin.incoming[0].summary.as_str()), (1, 3, "其余文件"));

    let dl = by("del_local.txt");
    assert_eq!((dl.local_status, dl.hint, dl.tree), ("deleted", "local_delete_server_edit", true));
    let ds = by("del_server.txt");
    assert_eq!((ds.local_status, ds.server_action, ds.hint, ds.tree), ("modified", "deleted", "local_edit_server_delete", true));
    assert_eq!(ds.incoming[0].revision, 3);
    let p = by("prop.txt");
    assert_eq!((p.local_status, p.hint, p.local_added), ("property", "property", Some(0)));
    let nw = by("nw.txt");
    assert_eq!((nw.local_status, nw.server_action, nw.hint), ("same_name_added", "added", "both_added"));
    assert_eq!(nw.local_added, Some(1));

    assert_eq!(svn(&["status"], Path::new(&b)), before, "the preflight changes nothing");
}

#[tokio::test]
async fn preflight_diff_shows_either_side() {
    if !tools_available() {
        return;
    }
    let (_fx, _a, b) = scenario();
    let local = preflight::preflight_diff(&b, "t.txt", "local", None, &none()).await.unwrap();
    assert_eq!((local.added, local.removed), (2, 1));
    let server = preflight::preflight_diff(&b, "t.txt", "server", None, &none()).await.unwrap();
    assert_eq!((server.added, server.removed), (1, 1));
    assert!(server.hunks[0].lines.iter().any(|l| l.kind == "add" && l.text == "SERVER"));
    let upto = preflight::preflight_diff(&b, "t.txt", "server", Some(2), &none()).await.unwrap();
    assert_eq!(upto.added, 1);
    // The server deleted this one: its change is the whole file going away.
    let gone = preflight::preflight_diff(&b, "del_server.txt", "server", None, &none()).await.unwrap();
    assert_eq!((gone.added, gone.removed), (0, 1), "{gone:?}");
    // A new file of the same name: the server's whole file is new.
    let new = preflight::preflight_diff(&b, "nw.txt", "server", None, &none()).await.unwrap();
    assert_eq!((new.added, new.removed), (1, 0));
    assert!(preflight::preflight_diff(&b, "t.txt", "both", None, &none()).await.is_err());
    assert!(preflight::preflight_diff(&b, "../x", "local", None, &none()).await.is_err());
}

#[tokio::test]
async fn server_choice_takes_the_server_version_and_trashes_the_local_one() {
    if !tools_available() {
        return;
    }
    let (fx, a, b) = scenario();
    let trashed: Mutex<Vec<(String, Vec<u8>)>> = Mutex::new(Vec::new());
    let trash = |p: &Path| -> Result<(), String> {
        trashed.lock().unwrap().push((p.file_name().unwrap().to_string_lossy().into_owned(), std::fs::read(p).unwrap_or_default()));
        Ok(())
    };
    let pick: Vec<(&str, &str)> = ALL.iter().map(|f| (*f, "server")).collect();
    let (res, id) = protect::update_with_choices_with(&fx.env, &b, 3, &choices(&pick), &none(), None, |_| {}, trash, false)
        .await
        .unwrap();
    assert_eq!(res.revision, 3);
    assert!(res.still_conflicted.is_empty(), "{res:?}");
    assert_eq!(res.took_server.len(), 6);
    assert_eq!(res.plain_updated, 1, "clean.txt");
    svn(&["update"], Path::new(&a));
    for f in ["t.txt", "bin.dat", "del_local.txt", "prop.txt", "nw.txt", "clean.txt"] {
        assert_eq!(bytes(&b, f), bytes(&a, f), "{f} equals the server's");
    }
    assert!(!Path::new(&b).join("del_server.txt").exists(), "the server deleted it");
    assert_eq!(prop(&b, "k", "prop.txt"), "server");
    assert_eq!(read(&b, "ok.txt"), "o-local\n", "no choice: the user's edit stays");
    assert!(conflicted(&b).is_empty());
    assert!(revisions(&b).iter().all(|r| *r == 3), "{:?}", revisions(&b));
    // What went to the trash is what the user had.
    let t = trashed.lock().unwrap().clone();
    let got = |name: &str| t.iter().find(|(n, _)| n == name).map(|(_, c)| c.clone());
    assert_eq!(got("t.txt").unwrap(), b"l1\nLOCAL\nl3\nl4\n");
    assert_eq!(got("bin.dat").unwrap(), b"\0\x07\x07");
    assert_eq!(got("del_server.txt").unwrap(), b"ds-local\n");
    assert_eq!(got("nw.txt").unwrap(), b"mine nw\n");
    assert_eq!(got("prop.txt").unwrap(), b"p\n");
    assert!(got("del_local.txt").is_none(), "nothing of it was on disk");
    assert_eq!(res.trashed, 5);

    // Undo the update: the user's state is back.
    let id = id.expect("an update snapshot");
    let undone = restore::undo_update(&fx.env, &b, &id, &none(), None, |_| {}).await.unwrap();
    assert_eq!(undone.revision, 1);
    assert_eq!(read(&b, "t.txt"), "l1\nLOCAL\nl3\nl4\n");
    assert_eq!(bytes(&b, "bin.dat"), b"\0\x07\x07");
    assert_eq!(read(&b, "del_server.txt"), "ds-local\n");
    assert_eq!(read(&b, "nw.txt"), "mine nw\n");
    assert_eq!(read(&b, "ok.txt"), "o-local\n");
    assert_eq!(prop(&b, "k", "prop.txt"), "local");
    assert!(!Path::new(&b).join("del_local.txt").exists());
    assert!(revisions(&b).iter().all(|r| *r == 1), "{:?}", revisions(&b));
}

#[tokio::test]
async fn local_choice_keeps_the_local_version_and_commits() {
    if !tools_available() {
        return;
    }
    let (fx, a, b) = scenario();
    let pick: Vec<(&str, &str)> = ALL.iter().map(|f| (*f, "local")).collect();
    let (res, id) = protect::update_with_choices_with(&fx.env, &b, 3, &choices(&pick), &none(), None, |_| {}, |_| Ok(()), false)
        .await
        .unwrap();
    assert!(res.still_conflicted.is_empty(), "{res:?}");
    assert!(res.notes.is_empty(), "{res:?}");
    assert_eq!(res.kept_local.len(), 6, "{res:?}");
    assert!(conflicted(&b).is_empty(), "{}", svn(&["status"], Path::new(&b)));
    assert_eq!(read(&b, "t.txt"), "l1\nLOCAL\nl3\nl4\n");
    assert_eq!(bytes(&b, "bin.dat"), b"\0\x07\x07");
    assert_eq!(read(&b, "del_server.txt"), "ds-local\n");
    assert_eq!(read(&b, "nw.txt"), "mine nw\n");
    assert!(!Path::new(&b).join("del_local.txt").exists());
    assert_eq!(prop(&b, "k", "prop.txt"), "local");
    assert_eq!(read(&b, "clean.txt"), "c-server\n");
    assert!(revisions(&b).iter().all(|r| *r == 3), "{:?}", revisions(&b));

    // It commits, and the server has the user's content afterwards.
    commit(&b, "以本地为准");
    svn(&["update"], Path::new(&a));
    assert_eq!(read(&a, "t.txt"), "l1\nLOCAL\nl3\nl4\n");
    assert_eq!(bytes(&a, "bin.dat"), b"\0\x07\x07");
    assert_eq!(read(&a, "del_server.txt"), "ds-local\n");
    assert_eq!(read(&a, "nw.txt"), "mine nw\n");
    assert!(!Path::new(&a).join("del_local.txt").exists());
    assert_eq!(prop(&a, "k", "prop.txt"), "local");

    // And the update can still be undone.
    assert!(id.is_some());
}

#[tokio::test]
async fn undo_after_keeping_local_versions_puts_everything_back() {
    if !tools_available() {
        return;
    }
    let (fx, _a, b) = scenario();
    let pick: Vec<(&str, &str)> = ALL.iter().map(|f| (*f, "local")).collect();
    let (_res, id) = protect::update_with_choices_with(&fx.env, &b, 3, &choices(&pick), &none(), None, |_| {}, |_| Ok(()), false)
        .await
        .unwrap();
    let undone = restore::undo_update(&fx.env, &b, &id.expect("an update snapshot"), &none(), None, |_| {}).await.unwrap();
    assert_eq!(undone.revision, 1);
    assert_eq!(undone.failed, 0, "{undone:?}");
    assert!(conflicted(&b).is_empty(), "{}", svn(&["status"], Path::new(&b)));
    assert_eq!(read(&b, "t.txt"), "l1\nLOCAL\nl3\nl4\n");
    assert_eq!(bytes(&b, "bin.dat"), b"\0\x07\x07");
    assert_eq!(read(&b, "nw.txt"), "mine nw\n");
    assert!(svn(&["status", "nw.txt"], Path::new(&b)).starts_with('A'), "still a planned add");
    assert_eq!(prop(&b, "k", "prop.txt"), "local");
}

#[tokio::test]
async fn later_and_unlisted_files_conflict_as_usual() {
    if !tools_available() {
        return;
    }
    let (fx, _a, b) = scenario();
    let pick = choices(&[("t.txt", "later"), ("bin.dat", "server"), ("prop.txt", "local")]);
    let (res, _) = protect::update_with_choices_with(&fx.env, &b, 3, &pick, &none(), None, |_| {}, |_| Ok(()), false)
        .await
        .unwrap();
    assert_eq!(res.revision, 3);
    assert!(res.still_conflicted.contains(&"t.txt".to_string()), "{res:?}");
    assert!(res.still_conflicted.contains(&"nw.txt".to_string()), "no choice at all: svn's own behaviour {res:?}");
    assert!(!res.still_conflicted.contains(&"bin.dat".to_string()));
    assert!(!res.still_conflicted.contains(&"prop.txt".to_string()));
    assert_eq!(res.kept_local, ["prop.txt"]);
    assert_eq!(res.took_server, ["bin.dat"]);
    let c = conflicted(&b);
    assert!(c.contains(&"t.txt".to_string()), "{c:?}");
    assert!(read(&b, "t.txt").contains("<<<<<<<"), "markers in the file");
    assert!(revisions(&b).iter().all(|r| *r == 3));
}

#[tokio::test]
async fn bad_choices_are_refused_before_anything_changes() {
    if !tools_available() {
        return;
    }
    let (fx, _a, b) = scenario();
    for bad in [choices(&[("t.txt", "mine")]), choices(&[("../x", "server")]), choices(&[("/etc/passwd", "server")])] {
        let err = protect::update_with_choices_with(&fx.env, &b, 3, &bad, &none(), None, |_| {}, |_| Ok(()), false).await;
        assert!(err.is_err());
    }
    assert_eq!(read(&b, "t.txt"), "l1\nLOCAL\nl3\nl4\n");
    assert!(revisions(&b).iter().all(|r| *r == 1));
    // A trash that fails stops the whole thing before the working copy is touched.
    let err = protect::update_with_choices_with(
        &fx.env,
        &b,
        3,
        &choices(&[("t.txt", "server")]),
        &none(),
        None,
        |_| {},
        |_| Err("没有回收站".into()),
        false,
    )
    .await;
    assert!(err.is_err());
    assert_eq!(read(&b, "t.txt"), "l1\nLOCAL\nl3\nl4\n");
    assert!(revisions(&b).iter().all(|r| *r == 1));
}

#[tokio::test]
async fn the_command_reports_progress_and_the_snapshot() {
    if !tools_available() {
        return;
    }
    let (fx, _a, b) = scenario();
    let (ctx, _rx) = Ctx::for_test(fx.env.config_dir.clone());
    let pre = commands::update_preflight(&ctx, b.clone(), None).await.unwrap();
    assert_eq!(pre.target, 3);
    let done = commands::svn_update_with_choices(&ctx, b.clone(), pre.target, choices(&[("t.txt", "local")]), None, false)
        .await
        .unwrap();
    assert_eq!((done.value.result.revision, done.value.pinned_revision), (3, None));
    assert!(done.snapshot_id.is_some());
    assert!(commands::svn_update_with_choices(&ctx, b.clone(), 0, choices(&[]), None, false).await.is_err());
}

#[test]
fn the_setting_defaults_to_on_and_can_be_switched() {
    use super::store::{apply_settings_patch, Settings};
    let current = Settings::default();
    assert!(current.update_preflight);
    let off = apply_settings_patch(&current, &serde_json::json!({ "update_preflight": false })).unwrap();
    assert!(!off.update_preflight);
    assert!(apply_settings_patch(&current, &serde_json::json!({ "update_preflight": "no" })).is_err());
    let old: Settings = serde_json::from_str("{}").unwrap();
    assert!(old.update_preflight, "a settings file without the field means on");
}

/// 20-line file: the user edits `local_line`, the server edits `server_line`.
fn apart(local_line: usize, server_line: usize) -> (Fixture, String, String) {
    let fx = Fixture::new();
    let a = fx.checkout("a");
    let b = fx.checkout("b");
    let body = |mark: Option<(usize, &str)>| -> String {
        (1..=20).map(|i| match mark { Some((n, t)) if n == i => format!("{t}\n"), _ => format!("line{i}\n") }).collect()
    };
    write(&a, "f.txt", &body(None));
    svn(&["add", "f.txt"], Path::new(&a));
    commit(&a, "初始");
    svn(&["update"], Path::new(&b));
    write(&a, "f.txt", &body(Some((server_line, "SERVER"))));
    commit(&a, "服务器改");
    write(&b, "f.txt", &body(Some((local_line, "LOCAL"))));
    (fx, a, b)
}

#[tokio::test]
async fn far_apart_edits_do_not_overlap_and_merge_cleanly() {
    if !tools_available() {
        return;
    }
    let (fx, _a, b) = apart(2, 18);
    let result = preflight::preflight(&b, &none()).await.unwrap();
    assert_eq!(result.files.len(), 1);
    assert!(!result.files[0].overlap, "{:?}", result.files[0]);
    assert_eq!(result.files[0].hint, "text");
    let (res, _) = protect::update_with_choices_with(&fx.env, &b, 2, &choices(&[("f.txt", "later")]), &none(), None, |_| {}, |_| Ok(()), false)
        .await
        .unwrap();
    assert!(res.still_conflicted.is_empty(), "{res:?}");
    assert!(conflicted(&b).is_empty());
    let text = read(&b, "f.txt");
    assert!(text.contains("LOCAL") && text.contains("SERVER"));
}

#[tokio::test]
async fn same_and_neighbouring_lines_overlap_and_really_conflict() {
    if !tools_available() {
        return;
    }
    for (local, server) in [(10, 10), (10, 11)] {
        let (fx, _a, b) = apart(local, server);
        let result = preflight::preflight(&b, &none()).await.unwrap();
        assert!(result.files[0].overlap, "{local}/{server}");
        let (res, _) = protect::update_with_choices_with(&fx.env, &b, 2, &choices(&[]), &none(), None, |_| {}, |_| Ok(()), false)
            .await
            .unwrap();
        // Neighbouring lines are reported as overlapping to be safe; svn itself may still merge them.
        if local == server {
            assert_eq!(res.still_conflicted, ["f.txt"], "{local}/{server}");
        }
    }
}

#[tokio::test]
async fn overlapping_files_are_listed_first() {
    if !tools_available() {
        return;
    }
    let fx = Fixture::new();
    let a = fx.checkout("a");
    let b = fx.checkout("b");
    let long: String = (1..=20).map(|i| format!("line{i}\n")).collect();
    write(&a, "f.txt", &long);
    write(&a, "z.txt", "z1\nz2\n");
    svn(&["add", "f.txt", "z.txt"], Path::new(&a));
    commit(&a, "初始");
    svn(&["update"], Path::new(&b));
    write(&a, "f.txt", &long.replace("line18", "SERVER"));
    write(&a, "z.txt", "z1\nZ-SERVER\n");
    commit(&a, "服务器改");
    write(&b, "f.txt", &long.replace("line2\n", "LOCAL\n"));
    write(&b, "z.txt", "z1\nZ-LOCAL\n");
    let result = preflight::preflight(&b, &none()).await.unwrap();
    let order: Vec<(&str, bool)> = result.files.iter().map(|f| (f.path.as_str(), f.overlap)).collect();
    assert_eq!(order, [("z.txt", true), ("f.txt", false)]);
}

fn snapshot_of_files(wc: &str) -> Vec<(String, Vec<u8>)> {
    let mut out = Vec::new();
    fn walk(root: &Path, dir: &Path, out: &mut Vec<(String, Vec<u8>)>) {
        let mut items: Vec<_> = std::fs::read_dir(dir).unwrap().flatten().collect();
        items.sort_by_key(|e| e.file_name());
        for e in items {
            if e.file_name() == ".svn" {
                continue;
            }
            let p = e.path();
            if p.is_dir() {
                walk(root, &p, out);
            } else {
                out.push((p.strip_prefix(root).unwrap().to_string_lossy().into_owned(), std::fs::read(&p).unwrap()));
            }
        }
    }
    walk(Path::new(wc), Path::new(wc), &mut out);
    out
}

#[tokio::test]
async fn an_update_that_left_conflicts_can_be_undone() {
    if !tools_available() {
        return;
    }
    let (fx, _a, b) = scenario();
    let files_before = snapshot_of_files(&b);
    let status_before = svn(&["status"], Path::new(&b));
    let pick: Vec<(&str, &str)> = ALL.iter().map(|f| (*f, "later")).collect();
    let (res, id) = protect::update_with_choices_with(&fx.env, &b, 3, &choices(&pick), &none(), None, |_| {}, |_| Ok(()), false)
        .await
        .unwrap();
    assert!(res.still_conflicted.len() >= 3, "{res:?}");
    assert!(!conflicted(&b).is_empty());
    let undone = restore::undo_update(&fx.env, &b, &id.unwrap(), &none(), None, |_| {}).await.unwrap();
    assert_eq!(undone.revision, 1);
    assert_eq!(undone.failed, 0, "{undone:?}");
    assert!(conflicted(&b).is_empty(), "{}", svn(&["status"], Path::new(&b)));
    assert_eq!(svn(&["status"], Path::new(&b)), status_before);
    let after = snapshot_of_files(&b);
    assert_eq!(after.iter().map(|(n, _)| n.as_str()).collect::<Vec<_>>(), files_before.iter().map(|(n, _)| n.as_str()).collect::<Vec<_>>(), "no .mine / .rN files left");
    assert_eq!(after, files_before, "same content as before the update");
    assert!(revisions(&b).iter().all(|r| *r == 1));
}

#[tokio::test]
async fn the_new_version_check_counts_files_changed_on_both_sides() {
    if !tools_available() {
        return;
    }
    let (fx, _a, b) = scenario();
    let (ctx, _rx) = Ctx::for_test(fx.env.config_dir.clone());
    let count = commands::svn_incoming_count(&ctx, b.clone(), None).await.unwrap();
    assert_eq!((count.base, count.head), (1, 3));
    assert_eq!(count.both_changed, 6, "{count:?}");
    assert!(count.files >= 7);
    // Nothing of the user's: nothing in common.
    let (fx2, _a2, b2) = scenario();
    svn(&["revert", "-R", "."], Path::new(&b2));
    std::fs::remove_file(Path::new(&b2).join("nw.txt")).unwrap();
    let (ctx2, _rx2) = Ctx::for_test(fx2.env.config_dir.clone());
    assert_eq!(commands::svn_incoming_count(&ctx2, b2.clone(), None).await.unwrap().both_changed, 0);
}

#[tokio::test]
async fn open_conflicts_are_told_before_the_next_update() {
    if !tools_available() {
        return;
    }
    let (fx, a, b) = scenario();
    let clean = preflight::preflight(&b, &none()).await.unwrap();
    assert_eq!(clean.old_conflicts.count, 0);
    protect::update_with_choices_with(&fx.env, &b, 3, &choices(&[("t.txt", "later")]), &none(), None, |_| {}, |_| Ok(()), true)
        .await
        .unwrap();
    write(&a, "clean.txt", "c-again\n");
    svn(&["update"], Path::new(&a));
    commit(&a, "r4");
    let again = preflight::preflight(&b, &none()).await.unwrap();
    assert!(again.old_conflicts.paths.contains(&"t.txt".to_string()), "{:?}", again.old_conflicts);
    assert_eq!(again.old_conflicts.count as usize, again.old_conflicts.paths.len());
}

#[tokio::test]
async fn files_kept_local_are_remembered_until_committed_or_reverted() {
    if !tools_available() {
        return;
    }
    let (fx, _a, b) = scenario();
    let (ctx, _rx) = Ctx::for_test(fx.env.config_dir.clone());
    assert!(commands::kept_local_list(&ctx, b.clone()).await.unwrap().is_empty());
    let done = commands::svn_update_with_choices(&ctx, b.clone(), 3, choices(&[("t.txt", "local"), ("bin.dat", "local"), ("prop.txt", "local")]), None, false)
        .await
        .unwrap();
    assert_eq!(done.value.result.kept_local.len(), 3);
    assert_eq!(commands::kept_local_list(&ctx, b.clone()).await.unwrap(), ["bin.dat", "prop.txt", "t.txt"]);
    // Survives a new context (a restart).
    let (ctx2, _rx2) = Ctx::for_test(fx.env.config_dir.clone());
    assert_eq!(commands::kept_local_list(&ctx2, b.clone()).await.unwrap().len(), 3);
    svn(&["revert", "bin.dat"], Path::new(&b));
    assert_eq!(commands::kept_local_list(&ctx2, b.clone()).await.unwrap(), ["prop.txt", "t.txt"]);
    svn(&["commit", "-m", "提交本地版本", "t.txt", "prop.txt"], Path::new(&b));
    assert!(commands::kept_local_list(&ctx2, b.clone()).await.unwrap().is_empty());
}

#[tokio::test]
async fn local_choice_without_a_conflict_still_ends_exactly_as_the_local_file() {
    if !tools_available() {
        return;
    }
    let (fx, a, b) = apart(2, 18);
    svn(&["propset", "svn:eol-style", "native", "f.txt"], Path::new(&b));
    let local_bytes = bytes(&b, "f.txt");
    let (ctx, _rx) = Ctx::for_test(fx.env.config_dir.clone());
    let done = commands::svn_update_with_choices(&ctx, b.clone(), 2, choices(&[("f.txt", "local")]), None, false)
        .await
        .unwrap();
    assert!(done.value.result.still_conflicted.is_empty());
    assert_eq!(done.value.result.kept_local, ["f.txt"]);
    assert_eq!(bytes(&b, "f.txt"), local_bytes, "no SERVER line mixed in");
    assert!(!read(&b, "f.txt").contains("SERVER"));
    assert_eq!(prop(&b, "svn:eol-style", "f.txt"), "native");
    assert!(revisions(&b).iter().all(|r| *r == 2));
    assert_eq!(commands::kept_local_list(&ctx, b.clone()).await.unwrap(), ["f.txt"]);
    commit(&b, "以本地为准");
    svn(&["update"], Path::new(&a));
    assert_eq!(bytes(&a, "f.txt"), local_bytes, "the server's change to that file is undone by the commit");
    assert!(commands::kept_local_list(&ctx, b.clone()).await.unwrap().is_empty());
}
