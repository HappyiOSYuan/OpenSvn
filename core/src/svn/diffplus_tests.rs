// Diff options, revert one change, patches and the external merge flow, against throw-away
// file:// repositories. Skipped when svn / svnadmin are not installed. No external GUI tool is
// started: the merge tool is a small shell script.

use std::path::Path;

use super::diffplus::{ChangeGroup, DiffOptions};
use super::error::{CommandError, ErrorKind};
use super::executor::SvnError;
use super::patch::{PatchCompare, PatchSource};
use super::rev_ops::Side;
use crate::commands;
use crate::diffplus_cmds::{self as dp, HunkRef};
use crate::rpc::Ctx;
use crate::snapshot::restore;
use crate::snapshot::tests::{code, read, s, svn, tools_available, write, Fixture};
use crate::snapshot::{hunk, patch_ops, query};

fn kind_of(error: SvnError) -> ErrorKind {
    CommandError::from(error).kind
}

fn lines(n: u32) -> String {
    (1..=n).map(|i| format!("line {i}\n")).collect()
}

fn ctx_of(fx: &Fixture) -> Ctx {
    Ctx::for_test(fx.env.config_dir.clone()).0
}

async fn diff_of(ctx: &Ctx, wc: &str, file: &str, options: DiffOptions) -> crate::svn::diff::DiffFile {
    commands::svn_diff(ctx, wc.to_string(), file.to_string(), None, false, None, None, Some(options)).await.unwrap()
}

fn hunk_ref(group: ChangeGroup, fingerprint: &str) -> HunkRef {
    HunkRef {
        old_start: group.old_start,
        old_count: group.old_count,
        new_start: group.new_start,
        new_count: group.new_count,
        fingerprint: fingerprint.to_string(),
    }
}

// ---- diff options ---------------------------------------------------------------------------

#[tokio::test]
async fn ignore_space_counts_what_it_hides_and_flags_whitespace_only_files() {
    if !tools_available() {
        return;
    }
    let fx = Fixture::new();
    let wc = fx.seeded(
        "w",
        &[
            ("Ctl.java", "class A {\n\tint a;\n\tint b;\n\tint c;\n\tint d;\n}\n"),
            ("Svc.java", "class B {\n    int a;   \n}\n"),
        ],
    );
    // Ctl: every line re-indented, one line really changed. Svc: only whitespace.
    write(&wc, "Ctl.java", "class A {\n    int a;\n    int b;\n    int c2;\n    int d;\n}\n");
    write(&wc, "Svc.java", "class B {\n  int a;\n}\n");
    let ctx = ctx_of(&fx);

    let plain = diff_of(&ctx, &wc, "Ctl.java", DiffOptions::default()).await;
    assert_eq!((plain.added, plain.removed), (4, 4));
    assert_eq!((plain.hidden_lines, plain.whitespace_only, plain.eol_mostly), (None, false, false));
    assert_eq!(plain.changes.len(), 1, "the four changed lines are one place");
    assert!(plain.fingerprint.is_some());

    let opts = DiffOptions { ignore_space: true, ignore_eol: false };
    let shown = diff_of(&ctx, &wc, "Ctl.java", opts).await;
    assert_eq!((shown.added, shown.removed), (1, 1));
    assert_eq!(shown.hidden_lines, Some(6));
    assert!(!shown.whitespace_only);

    let only = diff_of(&ctx, &wc, "Svc.java", opts).await;
    assert!(only.hunks.is_empty());
    assert!(only.whitespace_only);
    assert_eq!(only.hidden_lines, Some(2));
    // Without the option the same file shows its changes and is not "only whitespace".
    let normal = diff_of(&ctx, &wc, "Svc.java", DiffOptions::default()).await;
    assert!(!normal.hunks.is_empty() && !normal.whitespace_only);

    // The comparison view takes the same options.
    let cmp = commands::svn_compare_file(&ctx, wc.clone(), "Ctl.java".into(), 1, Side::Working, None, Some(opts)).await.unwrap();
    assert_eq!((cmp.added, cmp.removed, cmp.hidden_lines), (1, 1, Some(6)));
}

#[tokio::test]
async fn line_end_conversion_is_detected_and_hidden() {
    if !tools_available() {
        return;
    }
    let fx = Fixture::new();
    let crlf: String = (1..=20).map(|i| format!("row {i}\r\n")).collect();
    let wc = fx.seeded("w", &[("pom.xml", &crlf), ("b.txt", "x\n")]);
    // Converted to LF, with one line really changed.
    let lf: String = (1..=20).map(|i| if i == 7 { "row seven\n".to_string() } else { format!("row {i}\n") }).collect();
    write(&wc, "pom.xml", &lf);
    let ctx = ctx_of(&fx);

    let plain = diff_of(&ctx, &wc, "pom.xml", DiffOptions::default()).await;
    assert_eq!((plain.added, plain.removed), (20, 20));
    assert!(plain.eol_mostly, "all but one line is just the line ends");
    assert_eq!(plain.hidden_lines, None);

    let eol = diff_of(&ctx, &wc, "pom.xml", DiffOptions { ignore_space: false, ignore_eol: true }).await;
    assert_eq!((eol.added, eol.removed, eol.hidden_lines), (1, 1, Some(38)));
    assert!(eol.eol_mostly && !eol.whitespace_only);

    // An ordinary change is not "mostly line ends".
    write(&wc, "b.txt", "y\n");
    let small = diff_of(&ctx, &wc, "b.txt", DiffOptions::default()).await;
    assert!(!small.eol_mostly);
}

#[test]
fn the_options_are_stored_in_the_settings() {
    let dir = tempfile::tempdir().unwrap();
    let current = super::store::load_settings(dir.path());
    assert_eq!(current.diff_options, DiffOptions::default());
    let next = super::store::apply_settings_patch(&current, &serde_json::json!({"diff_options": {"ignore_space": true}})).unwrap();
    assert_eq!(next.diff_options, DiffOptions { ignore_space: true, ignore_eol: false });
    let both = super::store::apply_settings_patch(&next, &serde_json::json!({"diff_options": {"ignore_eol": true}})).unwrap();
    assert_eq!(both.diff_options, DiffOptions { ignore_space: true, ignore_eol: true });
    super::store::save_settings(dir.path(), &both).unwrap();
    assert_eq!(super::store::load_settings(dir.path()).diff_options, both.diff_options);
    assert!(super::store::apply_settings_patch(&current, &serde_json::json!({"diff_options": {"ignore_space": 1}})).is_err());
    assert!(super::store::apply_settings_patch(&current, &serde_json::json!({"diff_options": 1})).is_err());
}

// ---- revert one change --------------------------------------------------------------------------

fn three_places(wc: &str) {
    let mut text = lines(40);
    text = text.replace("line 5\n", "line FIVE\n").replace("line 20\n", "line 20\nadded after 20\n").replace("line 36\n", "");
    write(wc, "f.txt", &text);
}

#[tokio::test]
async fn revert_the_middle_place_then_the_last_then_undo() {
    if !tools_available() {
        return;
    }
    let fx = Fixture::new();
    let wc = fx.seeded("w", &[("f.txt", &lines(40))]);
    three_places(&wc);
    let ctx = ctx_of(&fx);
    let d = diff_of(&ctx, &wc, "f.txt", DiffOptions::default()).await;
    assert_eq!(
        d.changes,
        vec![
            ChangeGroup { old_start: 5, old_count: 1, new_start: 5, new_count: 1 },
            ChangeGroup { old_start: 21, old_count: 0, new_start: 21, new_count: 1 },
            ChangeGroup { old_start: 36, old_count: 1, new_start: 37, new_count: 0 },
        ]
    );
    let fp = d.fingerprint.clone().unwrap();

    // The middle place (the insertion): the other two stay.
    let done = dp::svn_revert_hunk(&ctx, wc.clone(), "f.txt".into(), hunk_ref(d.changes[1], &fp)).await.unwrap();
    let id = done.snapshot_id.clone().expect("a snapshot");
    let expected = lines(40).replace("line 5\n", "line FIVE\n").replace("line 36\n", "");
    assert_eq!(read(&wc, "f.txt"), expected);
    assert_eq!(code(&wc, "f.txt"), "M");
    let kept = query::list(&fx.env, &wc).into_iter().find(|x| x.id == id).unwrap();
    assert_eq!(kept.kind, "hunk");
    assert!(kept.title.contains("f.txt"), "{}", kept.title);
    assert_eq!(done.fingerprint, crate::svn::diffplus::fingerprint_of(&Path::new(&wc).join("f.txt")));

    // The old diff is stale now: the file changed after it was read.
    let stale = dp::svn_revert_hunk(&ctx, wc.clone(), "f.txt".into(), hunk_ref(d.changes[0], &fp)).await.unwrap_err();
    assert_eq!(stale.kind, ErrorKind::StaleDiff);
    assert_eq!(read(&wc, "f.txt"), expected, "a refused revert leaves the file alone");
    // A fingerprint that is right but a place that is gone is stale too.
    let again = diff_of(&ctx, &wc, "f.txt", DiffOptions::default()).await;
    assert_eq!(again.changes.len(), 2);
    let gone = dp::svn_revert_hunk(&ctx, wc.clone(), "f.txt".into(), hunk_ref(d.changes[1], again.fingerprint.as_deref().unwrap())).await.unwrap_err();
    assert_eq!(gone.kind, ErrorKind::StaleDiff);

    // The last place of the file.
    let last = dp::svn_revert_hunk(&ctx, wc.clone(), "f.txt".into(), hunk_ref(again.changes[1], again.fingerprint.as_deref().unwrap())).await.unwrap();
    assert_eq!(read(&wc, "f.txt"), lines(40).replace("line 5\n", "line FIVE\n"));
    // And the first: the file is back to BASE and no longer modified.
    let last_fp = diff_of(&ctx, &wc, "f.txt", DiffOptions::default()).await;
    assert_eq!(last_fp.fingerprint, last.fingerprint);
    dp::svn_revert_hunk(&ctx, wc.clone(), "f.txt".into(), hunk_ref(last_fp.changes[0], last.fingerprint.as_deref().unwrap())).await.unwrap();
    assert_eq!(read(&wc, "f.txt"), lines(40));
    assert_eq!(code(&wc, "f.txt"), "");

    // Undo the first revert: the time machine writes the whole file of that moment back (it was
    // changed later, so the caller says "overwrite").
    let choices = std::iter::once(("f.txt".to_string(), "overwrite".to_string())).collect();
    let restored = restore::restore(&fx.env, &wc, &id, &[], &choices, None).await.unwrap();
    assert_eq!(restored.restored, 1);
    assert_eq!(
        read(&wc, "f.txt"),
        lines(40).replace("line 5\n", "line FIVE\n").replace("line 20\n", "line 20\nadded after 20\n").replace("line 36\n", "")
    );
    assert_eq!(code(&wc, "f.txt"), "M");
}

#[tokio::test]
async fn undo_right_after_the_revert_needs_no_choice() {
    if !tools_available() {
        return;
    }
    let fx = Fixture::new();
    let wc = fx.seeded("w", &[("f.txt", &lines(10))]);
    write(&wc, "f.txt", &lines(10).replace("line 3\n", "three\n"));
    let ctx = ctx_of(&fx);
    let d = diff_of(&ctx, &wc, "f.txt", DiffOptions::default()).await;
    let done = dp::svn_revert_hunk(&ctx, wc.clone(), "f.txt".into(), hunk_ref(d.changes[0], d.fingerprint.as_deref().unwrap())).await.unwrap();
    assert_eq!(read(&wc, "f.txt"), lines(10));
    let restored = restore::restore(&fx.env, &wc, &done.snapshot_id.unwrap(), &[], &Default::default(), None).await.unwrap();
    assert_eq!((restored.restored, restored.kept), (1, 0));
    assert_eq!(read(&wc, "f.txt"), lines(10).replace("line 3\n", "three\n"));
}

#[tokio::test]
async fn only_modified_text_files_can_be_reverted_by_place() {
    if !tools_available() {
        return;
    }
    let fx = Fixture::new();
    let wc = fx.seeded("w", &[("f.txt", &lines(5)), ("clean.txt", "c\n")]);
    write(&wc, "new.txt", "n\n");
    svn(&["add", "new.txt"], Path::new(&wc));
    let any = ChangeGroup { old_start: 1, old_count: 0, new_start: 1, new_count: 1 };
    let err = hunk::revert_hunk(&fx.env, &wc, "new.txt", any, "x").await.unwrap_err();
    assert!(matches!(err, SvnError::Refused(_)), "{err:?}");
    let err = hunk::revert_hunk(&fx.env, &wc, "clean.txt", any, "x").await.unwrap_err();
    assert!(matches!(err, SvnError::Refused(_)), "{err:?}");
    assert!(hunk::revert_hunk(&fx.env, &wc, "../x", any, "x").await.is_err());
    assert!(hunk::revert_hunk(&fx.env, &wc, "missing.txt", any, "x").await.is_err());
}

#[tokio::test]
async fn crlf_files_and_files_without_a_final_newline_keep_their_line_ends() {
    if !tools_available() {
        return;
    }
    let fx = Fixture::new();
    let crlf: String = (1..=12).map(|i| format!("r{i}\r\n")).collect();
    let wc = fx.seeded("w", &[("c.txt", &crlf), ("n.txt", "a\nb\nc")]);
    write(&wc, "c.txt", &crlf.replace("r6\r\n", "R6\r\n"));
    write(&wc, "n.txt", "a\nb\nC");
    let ctx = ctx_of(&fx);
    let d = diff_of(&ctx, &wc, "c.txt", DiffOptions::default()).await;
    dp::svn_revert_hunk(&ctx, wc.clone(), "c.txt".into(), hunk_ref(d.changes[0], d.fingerprint.as_deref().unwrap())).await.unwrap();
    assert_eq!(std::fs::read(Path::new(&wc).join("c.txt")).unwrap(), crlf.as_bytes());
    let d = diff_of(&ctx, &wc, "n.txt", DiffOptions::default()).await;
    dp::svn_revert_hunk(&ctx, wc.clone(), "n.txt".into(), hunk_ref(d.changes[0], d.fingerprint.as_deref().unwrap())).await.unwrap();
    assert_eq!(read(&wc, "n.txt"), "a\nb\nc");
    assert_eq!(code(&wc, "n.txt"), "");
}

// ---- patches --------------------------------------------------------------------------------

fn working_copy_with_changes(fx: &Fixture) -> String {
    let wc = fx.seeded("w", &[("a.txt", &lines(12)), ("dir/b.txt", "b1\nb2\n"), ("bin.dat", "x"), ("gone.txt", "g\n"), ("keep.txt", "k\n")]);
    svn(&["propset", "svn:mime-type", "application/octet-stream", "bin.dat"], Path::new(&wc));
    svn(&["commit", "-m", "mime"], Path::new(&wc));
    write(&wc, "a.txt", &lines(12).replace("line 4\n", "four\n"));
    write(&wc, "dir/b.txt", "b1\nb2\nb3\n");
    write(&wc, "bin.dat", "xyz");
    write(&wc, "new.txt", "token: \"ghp_abcdefghij1234567890\"\n");
    svn(&["add", "new.txt"], Path::new(&wc));
    write(&wc, "loose.txt", "not added\n");
    std::fs::remove_file(Path::new(&wc).join("gone.txt")).unwrap();
    wc
}

#[tokio::test]
async fn patch_of_local_changes_lists_what_cannot_be_written() {
    if !tools_available() {
        return;
    }
    let fx = Fixture::new();
    let wc = working_copy_with_changes(&fx);
    let ctx = ctx_of(&fx);

    let all = dp::svn_patch_create(&ctx, wc.clone(), PatchSource::default(), true, None).await.unwrap();
    let paths: Vec<&str> = all.files.iter().map(|f| f.path.as_str()).collect();
    assert_eq!(paths, vec!["a.txt", "dir/b.txt", "new.txt"]);
    assert!(all.text.contains("diff --git a/a.txt b/a.txt") && all.text.contains("new file mode"), "{}", all.text);
    assert_eq!((all.added, all.removed), (1 + 1 + 1, 1));
    let new = all.files.iter().find(|f| f.path == "new.txt").unwrap();
    assert_eq!(new.status, "added");
    let reasons: Vec<(&str, &str)> = all.skipped.iter().map(|k| (k.path.as_str(), k.reason.as_str())).collect();
    assert!(reasons.contains(&("bin.dat", "binary")), "{reasons:?}");
    assert!(reasons.contains(&("gone.txt", "missing")), "{reasons:?}");
    assert!(!reasons.iter().any(|(p, _)| *p == "loose.txt"), "untracked files are not listed when nothing was asked for");
    assert_eq!(all.secrets.len(), 1);
    assert_eq!((all.secrets[0].file.as_str(), all.secrets[0].kind, all.secrets[0].line), ("new.txt", "secret", Some(1)));

    // Plain svn format: no git headers.
    let plain = dp::svn_patch_create(&ctx, wc.clone(), PatchSource::default(), false, None).await.unwrap();
    assert!(!plain.text.contains("diff --git") && plain.text.contains("Index: a.txt"));

    // Named files: the ones svn cannot take say why.
    let named = PatchSource { targets: Some(s(&["a.txt", "loose.txt", "bin.dat", "keep.txt", "gone.txt", "nope.txt"])), ..PatchSource::default() };
    let some = dp::svn_patch_create(&ctx, wc.clone(), named, true, None).await.unwrap();
    assert_eq!(some.files.iter().map(|f| f.path.as_str()).collect::<Vec<_>>(), vec!["a.txt"]);
    let mut reasons: Vec<(String, String)> = some.skipped.iter().map(|k| (k.path.clone(), k.reason.clone())).collect();
    reasons.sort();
    assert_eq!(
        reasons,
        vec![
            ("bin.dat".to_string(), "binary".to_string()),
            ("gone.txt".to_string(), "missing".to_string()),
            ("keep.txt".to_string(), "unchanged".to_string()),
            ("loose.txt".to_string(), "unversioned".to_string()),
            ("nope.txt".to_string(), "missing".to_string()),
        ]
    );
    assert!(some.secrets.is_empty());
    assert!(dp::svn_patch_create(&ctx, wc.clone(), PatchSource { targets: Some(s(&["../x"])), ..PatchSource::default() }, true, None).await.is_err());
}

#[tokio::test]
async fn conflicted_files_stay_out_of_the_patch() {
    if !tools_available() {
        return;
    }
    let fx = Fixture::new();
    let wc = fx.seeded("w", &[("c.txt", "one\ntwo\nthree\n"), ("ok.txt", "ok\n")]);
    let other = fx.checkout("o");
    write(&other, "c.txt", "one\nTWO other\nthree\n");
    svn(&["commit", "-m", "other"], Path::new(&other));
    write(&wc, "c.txt", "one\nTWO mine\nthree\n");
    write(&wc, "ok.txt", "ok2\n");
    svn(&["update", "--accept", "postpone"], Path::new(&wc));
    assert_eq!(code(&wc, "c.txt"), "C");
    let ctx = ctx_of(&fx);
    let made = dp::svn_patch_create(&ctx, wc.clone(), PatchSource::default(), true, None).await.unwrap();
    assert_eq!(made.files.iter().map(|f| f.path.as_str()).collect::<Vec<_>>(), vec!["ok.txt"]);
    assert!(made.skipped.iter().any(|k| k.path == "c.txt" && k.reason == "conflict"), "{:?}", made.skipped);
}

#[tokio::test]
async fn patch_of_a_commit_and_a_comparison() {
    if !tools_available() {
        return;
    }
    let fx = Fixture::new();
    let wc = fx.seeded("w", &[("a.txt", &lines(8)), ("b.txt", "b\n")]);
    write(&wc, "a.txt", &lines(8).replace("line 2\n", "two\n"));
    write(&wc, "c.txt", "c\n");
    svn(&["add", "c.txt"], Path::new(&wc));
    svn(&["commit", "-m", "r2"], Path::new(&wc));
    write(&wc, "b.txt", "b2\n");
    svn(&["commit", "-m", "r3"], Path::new(&wc));
    let ctx = ctx_of(&fx);

    let commit = dp::svn_patch_create(&ctx, wc.clone(), PatchSource { revision: Some(2), ..PatchSource::default() }, true, None).await.unwrap();
    assert_eq!(commit.files.iter().map(|f| f.path.as_str()).collect::<Vec<_>>(), vec!["a.txt", "c.txt"]);
    assert!(commit.text.contains("-line 2") && commit.text.contains("+two"));
    let narrowed = dp::svn_patch_create(
        &ctx,
        wc.clone(),
        PatchSource { revision: Some(2), targets: Some(s(&["c.txt"])), ..PatchSource::default() },
        false,
        None,
    )
    .await
    .unwrap();
    assert_eq!(narrowed.files.len(), 1);
    assert_eq!(narrowed.files[0].status, "added");

    let compare = PatchSource {
        compare: Some(PatchCompare { rev_a: 1, rev_b: Side::Revision(3), target: None }),
        ..PatchSource::default()
    };
    let made = dp::svn_patch_create(&ctx, wc.clone(), compare, true, None).await.unwrap();
    assert_eq!(made.files.iter().map(|f| f.path.as_str()).collect::<Vec<_>>(), vec!["a.txt", "b.txt", "c.txt"]);
    // Against the working copy, with a local edit on top.
    write(&wc, "b.txt", "b3\n");
    let working = PatchSource {
        compare: Some(PatchCompare { rev_a: 1, rev_b: Side::Working, target: Some("b.txt".into()) }),
        ..PatchSource::default()
    };
    let w = dp::svn_patch_create(&ctx, wc.clone(), working, false, None).await.unwrap();
    assert_eq!(w.files.len(), 1);
    assert!(w.text.contains("+b3"), "{}", w.text);
    // Both a commit and a comparison is not a question.
    let both = PatchSource { revision: Some(2), compare: Some(PatchCompare { rev_a: 1, rev_b: Side::Working, target: None }), ..PatchSource::default() };
    assert!(dp::svn_patch_create(&ctx, wc.clone(), both, true, None).await.is_err());
}

fn save(fx: &Fixture, name: &str, text: &str) -> String {
    let file = fx.root.join(name);
    std::fs::write(&file, text).unwrap();
    file.to_string_lossy().into_owned()
}

#[tokio::test]
async fn preview_shows_offsets_rejects_and_local_changes() {
    if !tools_available() {
        return;
    }
    let fx = Fixture::new();
    // The patch author's file; the receiver's copy has two extra lines on top and a changed line.
    let author = fx.seeded("author", &[("a.txt", &lines(30)), ("b.txt", "b\n"), ("c.txt", "c1\nc2\nc3\n")]);
    write(&author, "a.txt", &lines(30).replace("line 3\n", "three\n").replace("line 25\n", "twenty-five\n"));
    write(&author, "c.txt", "c1\nC2\nc3\n");
    write(&author, "b.txt", "B\n");
    write(&author, "n.txt", "n1\nn2\n");
    svn(&["add", "n.txt"], Path::new(&author));
    let ctx = ctx_of(&fx);
    let made = dp::svn_patch_create(&ctx, author.clone(), PatchSource::default(), true, None).await.unwrap();
    let patch = save(&fx, "fee.patch", &made.text);

    let wc = fx.checkout("w");
    write(&wc, "a.txt", &format!("extra 1\nextra 2\n{}", lines(30).replace("line 25\n", "twenty-five\n")));
    write(&wc, "c.txt", "c1\nlocal\nc3\n");
    write(&wc, "b.txt", "B\n");
    let p = dp::svn_patch_preview(wc.clone(), patch.clone(), None, false).await.unwrap();
    assert!(p.is_patch);
    assert_eq!((p.strip, p.auto_strip, p.reverse), (0, false, false));
    let file = |name: &str| p.files.iter().find(|f| f.path == name).unwrap();
    // a.txt: the first hunk moved two lines down; the second one's lines were edited locally.
    assert_eq!(file("a.txt").action, "conflict");
    assert_eq!((file("a.txt").hunks, file("a.txt").rejected), (2, 1));
    assert_eq!(file("a.txt").offsets.len(), 1, "{:?}", file("a.txt"));
    assert_eq!(file("a.txt").offsets[0].offset, Some(2));
    assert!(file("a.txt").local_changes);
    assert_eq!(file("a.txt").rejected_hunks[0].old_start, 22);
    // b.txt already has the patch's change.
    assert_eq!((file("b.txt").action.as_str(), file("b.txt").already_applied, file("b.txt").rejected), ("merged", 1, 0));
    // c.txt: the local edit sits on the changed line, so the hunk is rejected.
    assert_eq!(file("c.txt").action, "conflict");
    assert_eq!(file("c.txt").rejected, 1);
    assert_eq!(file("c.txt").rejected_hunks[0].header, "@@ -1,3 +1,3 @@");
    assert!(file("c.txt").rejected_hunks[0].lines.iter().any(|l| l == "+C2"));
    assert_eq!(file("n.txt").action, "add");
    assert_eq!(file("n.txt").added_lines, 2);
    assert!(!file("n.txt").local_changes);
    assert_eq!(p.rejected_hunks, 2);
    assert_eq!(p.applicable, 3);
    // A preview writes nothing.
    assert!(!Path::new(&wc).join("n.txt").exists());
    assert_eq!(read(&wc, "c.txt"), "c1\nlocal\nc3\n");

    // Not a patch at all.
    let junk = save(&fx, "notes.txt", "release notes\nnothing to see\n");
    let nothing = dp::svn_patch_preview(wc.clone(), junk, None, false).await.unwrap();
    assert!(!nothing.is_patch && nothing.files.is_empty());
    assert!(dp::svn_patch_preview(wc.clone(), "/no/such/file".into(), None, false).await.is_err());
}

#[tokio::test]
async fn preview_finds_the_strip_level_and_reverse_works() {
    if !tools_available() {
        return;
    }
    let fx = Fixture::new();
    let wc = fx.seeded("w", &[("sub/a.txt", "one\ntwo\nthree\n"), ("sub/dir/b.txt", "b\n")]);
    // A patch made one directory up: every path starts with trunk/.
    let patch = "Index: trunk/sub/a.txt\n===================================================================\n--- trunk/sub/a.txt\t(revision 1)\n+++ trunk/sub/a.txt\t(working copy)\n@@ -1,3 +1,3 @@\n one\n-two\n+TWO\n three\nIndex: trunk/sub/dir/b.txt\n===================================================================\n--- trunk/sub/dir/b.txt\t(revision 1)\n+++ trunk/sub/dir/b.txt\t(working copy)\n@@ -1 +1,2 @@\n b\n+b2\n";
    let file = save(&fx, "up.patch", patch);
    let auto = dp::svn_patch_preview(wc.clone(), file.clone(), None, false).await.unwrap();
    assert_eq!((auto.strip, auto.auto_strip), (1, true));
    assert_eq!(auto.strips.iter().map(|c| (c.strip, c.found, c.missing)).collect::<Vec<_>>(), vec![(0, 0, 2), (1, 2, 0), (2, 0, 2)]);
    assert_eq!(auto.files.iter().map(|f| f.path.as_str()).collect::<Vec<_>>(), vec!["sub/a.txt", "sub/dir/b.txt"]);
    assert_eq!((auto.applicable, auto.missing), (2, 0));
    // The caller can ask for no stripping: nothing is found.
    let zero = dp::svn_patch_preview(wc.clone(), file.clone(), Some(0), false).await.unwrap();
    assert_eq!((zero.strip, zero.auto_strip, zero.missing, zero.applicable), (0, false, 2, 0));
    assert!(zero.files.iter().all(|f| f.missing && f.action == "missing"));

    // Apply it, then reverse it.
    let applied = patch_ops::apply(&fx.env, &wc, &file, None, false).await.unwrap();
    assert_eq!((applied.strip, applied.changed, applied.rejected_hunks), (1, 2, 0));
    assert_eq!(read(&wc, "sub/a.txt"), "one\nTWO\nthree\n");
    let back = dp::svn_patch_preview(wc.clone(), file.clone(), None, true).await.unwrap();
    assert!(back.reverse && back.files.iter().all(|f| f.action == "update" && f.local_changes));
    patch_ops::apply(&fx.env, &wc, &file, None, true).await.unwrap();
    assert_eq!(read(&wc, "sub/a.txt"), "one\ntwo\nthree\n");
    assert_eq!(read(&wc, "sub/dir/b.txt"), "b\n");
    assert_eq!(code(&wc, "sub/a.txt"), "");

    // A patch for another project: nothing is found at any level.
    let other = save(&fx, "other.patch", "--- elsewhere/x.txt\n+++ elsewhere/x.txt\n@@ -1 +1 @@\n-a\n+b\n");
    let miss = dp::svn_patch_preview(wc.clone(), other.clone(), None, false).await.unwrap();
    assert_eq!((miss.strip, miss.applicable, miss.missing), (0, 0, 1));
    let err = patch_ops::apply(&fx.env, &wc, &other, None, false).await.unwrap_err();
    assert_eq!(kind_of(err), ErrorKind::PatchFailed);
}

#[tokio::test]
async fn apply_stores_a_snapshot_and_undo_puts_everything_back() {
    if !tools_available() {
        return;
    }
    let fx = Fixture::new();
    let author = fx.seeded("author", &[("a.txt", &lines(10)), ("c.txt", "c1\nc2\nc3\n"), ("old.txt", "old\n")]);
    write(&author, "a.txt", &lines(10).replace("line 2\n", "two\n"));
    write(&author, "c.txt", "c1\nC2\nc3\n");
    std::fs::create_dir(Path::new(&author).join("newdir")).unwrap();
    write(&author, "newdir/n.txt", "n1\n");
    svn(&["add", "newdir"], Path::new(&author));
    svn(&["delete", "old.txt"], Path::new(&author));
    let ctx = ctx_of(&fx);
    let made = dp::svn_patch_create(&ctx, author.clone(), PatchSource::default(), true, None).await.unwrap();
    let patch = save(&fx, "all.patch", &made.text);

    let wc = fx.checkout("w");
    // a.txt carries a local edit elsewhere; c.txt carries one that collides with the patch.
    write(&wc, "a.txt", &lines(10).replace("line 9\n", "nine local\n"));
    write(&wc, "c.txt", "c1\nlocal\nc3\n");
    let before_a = read(&wc, "a.txt");
    let applied = dp::svn_patch_apply(&ctx, wc.clone(), patch.clone(), None, false).await.unwrap();
    let id = applied.snapshot_id.clone().expect("a snapshot");
    assert_eq!(read(&wc, "a.txt"), lines(10).replace("line 2\n", "two\n").replace("line 9\n", "nine local\n"));
    assert_eq!(read(&wc, "newdir/n.txt"), "n1\n");
    assert!(!Path::new(&wc).join("old.txt").exists());
    assert_eq!(applied.rejected_hunks, 1);
    assert_eq!(applied.rejects, vec!["c.txt.svnpatch.rej"]);
    assert!(Path::new(&wc).join("c.txt.svnpatch.rej").is_file());
    assert_eq!(read(&wc, "c.txt"), "c1\nlocal\nc3\n", "a rejected hunk leaves the file as it was");

    let item = query::list(&fx.env, &wc).into_iter().find(|x| x.id == id).unwrap();
    assert_eq!((item.kind.as_str(), item.undoable), ("patch", true));
    assert!(item.title.contains("all.patch"));
    assert!(item.paths.contains(&"a.txt".to_string()), "{:?}", item.paths);
    let info = item.patch.unwrap();
    assert!(info.added.contains(&"newdir/n.txt".to_string()) && info.added_dirs.contains(&"newdir".to_string()), "{info:?}");

    let undone = dp::svn_patch_undo(&ctx, wc.clone(), id.clone()).await.unwrap();
    assert!(undone.failed.is_empty(), "{:?}", undone.failed);
    assert_eq!(read(&wc, "a.txt"), before_a, "local edits come back too");
    assert_eq!(read(&wc, "c.txt"), "c1\nlocal\nc3\n");
    assert!(!Path::new(&wc).join("newdir").exists(), "the directory the patch made is gone");
    assert!(!Path::new(&wc).join("c.txt.svnpatch.rej").exists());
    assert_eq!(read(&wc, "old.txt"), "old\n");
    assert_eq!(code(&wc, "old.txt"), "");
    assert_eq!(code(&wc, "a.txt"), "M");
    let all = svn(&["status"], Path::new(&wc));
    assert_eq!(all.lines().filter(|l| !l.trim().is_empty()).count(), 2, "{all}");
    // Once is enough.
    assert!(dp::svn_patch_undo(&ctx, wc.clone(), id).await.is_err());
}

#[tokio::test]
async fn reject_files_are_cleaned_by_their_svn_names_only() {
    if !tools_available() {
        return;
    }
    let fx = Fixture::new();
    let wc = fx.seeded("w", &[("a.txt", "a\n"), ("src/x.java", "x\n")]);
    write(&wc, "a.txt.svnpatch.rej", "rej\n");
    write(&wc, "src/x.java.2.svnpatch.rej", "rej\n");
    let out = patch_ops::clean_rejects_with(&wc, &s(&["a.txt.svnpatch.rej", "src/x.java.2.svnpatch.rej", "gone.svnpatch.rej"]), |p| std::fs::remove_file(p).map_err(|e| e.to_string())).unwrap();
    assert_eq!(out.removed, vec!["a.txt.svnpatch.rej", "src/x.java.2.svnpatch.rej"]);
    assert!(out.failed.is_empty());
    assert!(!Path::new(&wc).join("a.txt.svnpatch.rej").exists());
    // Anything else is refused, and nothing is deleted.
    let err = patch_ops::clean_rejects_with(&wc, &s(&["a.txt"]), |_| Ok(())).unwrap_err();
    assert!(matches!(err, SvnError::Refused(_)));
    assert!(Path::new(&wc).join("a.txt").exists());
    assert!(patch_ops::clean_rejects_with(&wc, &s(&["../a.svnpatch.rej"]), |_| Ok(())).is_err());
}

// ---- external merge ---------------------------------------------------------------------------

#[cfg(unix)]
#[tokio::test]
async fn external_merge_waits_counts_markers_and_stores_the_conflict() {
    use std::os::unix::fs::PermissionsExt;
    if !tools_available() {
        return;
    }
    let fx = Fixture::new();
    let wc = fx.seeded("w", &[("f.txt", "one\ntwo\nthree\n"), ("g.txt", "one\ntwo\nthree\n")]);
    let other = fx.checkout("o");
    for file in ["f.txt", "g.txt"] {
        write(&other, file, "one\nTWO theirs\nthree\n");
        write(&wc, file, "one\nTWO mine\nthree\n");
    }
    svn(&["commit", "-m", "theirs"], Path::new(&other));
    svn(&["update", "--accept", "postpone"], Path::new(&wc));
    assert_eq!((code(&wc, "f.txt").as_str(), code(&wc, "g.txt").as_str()), ("C", "C"));
    let marked = read(&wc, "f.txt");
    assert!(marked.contains("<<<<<<<"));

    // A "merge tool": writes the merged text into $MERGED (argument 4) and records its arguments.
    let tool = fx.root.join("merge tool.sh");
    std::fs::write(
        &tool,
        "#!/bin/sh\nprintf '%s\\n' \"$@\" > \"$4.args\"\nif [ \"$MODE\" = x ]; then :; fi\nprintf 'one\\nTWO merged\\nthree\\n' > \"$4\"\nexit 0\n",
    )
    .unwrap();
    std::fs::set_permissions(&tool, std::fs::Permissions::from_mode(0o755)).unwrap();
    let dir = fx.env.config_dir.clone();
    std::fs::create_dir_all(&dir).unwrap();
    let mut settings = super::store::load_settings(&dir);
    settings = super::store::apply_settings_patch(
        &settings,
        &serde_json::json!({"ext_tools": {
            "diff_tool": "custom",
            "custom_diff": format!("\"{}\" $LEFT $RIGHT", tool.display()),
            "merge_tool": "custom",
            "custom_merge": format!("\"{}\" $BASE $MINE $THEIRS $MERGED", tool.display()),
        }}),
    )
    .unwrap();
    super::store::save_settings(&dir, &settings).unwrap();
    let ctx = ctx_of(&fx);

    let merged = dp::ext_tool_merge(&ctx, wc.clone(), "f.txt".into(), None).await.unwrap();
    assert_eq!((merged.exit_code, merged.remaining, merged.file_changed), (Some(0), 0, true));
    assert_eq!(read(&wc, "f.txt"), "one\nTWO merged\nthree\n");
    // The tool got svn's three files and the working file.
    let args = std::fs::read_to_string(Path::new(&wc).join("f.txt.args")).unwrap();
    let args: Vec<&str> = args.lines().collect();
    assert!(args[0].ends_with("f.txt.r1") && args[1].ends_with("f.txt.mine") && args[2].ends_with("f.txt.r2") && args[3].ends_with("/f.txt"), "{args:?}");
    // Still conflicted until the user marks it resolved.
    assert_eq!(code(&wc, "f.txt"), "C");
    // The time machine holds the file as it was (with the markers).
    let item = query::list(&fx.env, &wc).into_iter().find(|x| Some(&x.id) == merged.snapshot_id.as_ref()).unwrap();
    assert_eq!(item.kind, "extmerge");
    let choices = std::iter::once(("f.txt".to_string(), "overwrite".to_string())).collect();
    restore::restore(&fx.env, &wc, &item.id, &[], &choices, None).await.unwrap();
    assert_eq!(read(&wc, "f.txt"), marked);
    assert_eq!(code(&wc, "f.txt"), "C", "restoring the markers does not resolve anything");
    dp::ext_tool_merge(&ctx, wc.clone(), "f.txt".into(), None).await.unwrap();

    // Mark it resolved with the working file as it is.
    svn_resolved(&ctx, &wc).await;
    assert_eq!(code(&wc, "f.txt"), "M");

    // A tool that leaves markers behind (and exits with an error) is counted, not refused.
    let lazy = fx.root.join("lazy.sh");
    std::fs::write(&lazy, "#!/bin/sh\nprintf 'a\\n<<<<<<< x\\nb\\n=======\\nc\\n>>>>>>> y\\n<<<<<<< x\\n' > \"$1\"\nexit 3\n").unwrap();
    std::fs::set_permissions(&lazy, std::fs::Permissions::from_mode(0o755)).unwrap();
    let patch = serde_json::json!({"ext_tools": {"merge_tool": "custom", "custom_merge": format!("\"{}\" $MERGED $MINE $THEIRS", lazy.display())}});
    let next = super::store::apply_settings_patch(&super::store::load_settings(&dir), &patch).unwrap();
    super::store::save_settings(&dir, &next).unwrap();
    let left = dp::ext_tool_merge(&ctx_of(&fx), wc.clone(), "g.txt".into(), None).await.unwrap();
    assert_eq!((left.exit_code, left.remaining, left.marker_lines.clone()), (Some(3), 2, vec![2, 7]));
    // A file that is not in conflict is refused before any tool starts.
    let refused = dp::ext_tool_merge(&ctx_of(&fx), wc.clone(), "f.txt".into(), None).await.unwrap_err();
    assert_eq!(refused.kind, ErrorKind::Other);
    // A tool that is not chosen is `tool_not_found`.
    let cleared = super::store::apply_settings_patch(&next, &serde_json::json!({"ext_tools": {"diff_tool": "none", "merge_tool": "same"}})).unwrap();
    super::store::save_settings(&dir, &cleared).unwrap();
    let missing = dp::ext_tool_merge(&ctx_of(&fx), wc.clone(), "g.txt".into(), None).await.unwrap_err();
    assert_eq!(missing.kind, ErrorKind::ToolNotFound);
}

#[cfg(unix)]
async fn svn_resolved(ctx: &Ctx, wc: &str) {
    let done = dp::svn_resolve_working(ctx, wc.to_string(), s(&["f.txt"])).await.unwrap();
    assert!(!done.trashed);
}
