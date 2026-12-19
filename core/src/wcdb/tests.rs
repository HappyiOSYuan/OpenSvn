// wc.db candidate tests against real throw-away repositories. Skipped without svn / svnadmin.

use std::fs::{self, File};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{Duration, Instant, SystemTime};

use super::*;

fn have(tool: &str) -> bool {
    Command::new(tool).arg("--version").output().is_ok()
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

struct Fx {
    root: PathBuf,
    repo_url: String,
    wc: PathBuf,
}

impl Drop for Fx {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.root);
    }
}

impl Fx {
    fn new(files: &[(&str, &str)]) -> Option<Fx> {
        if !have("svn") || !have("svnadmin") {
            eprintln!("skipping: svn / svnadmin not available");
            return None;
        }
        static N: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
        let root = std::env::temp_dir().join(format!(
            "opensvn-wcdb-{}-{}",
            std::process::id(),
            N.fetch_add(1, std::sync::atomic::Ordering::SeqCst)
        ));
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(&root).unwrap();
        let repo = root.join("repo");
        assert!(Command::new("svnadmin").arg("create").arg(&repo).status().unwrap().success());
        let repo_url = format!("file://{}", repo.display());
        let wc = root.join("wc");
        svn(&["checkout", &repo_url, wc.to_str().unwrap()], &root);
        for (name, body) in files {
            let p = wc.join(name);
            fs::create_dir_all(p.parent().unwrap()).unwrap();
            fs::write(&p, body).unwrap();
        }
        svn(&["add", "--force", "."], &wc);
        svn(&["commit", "-m", "init"], &wc);
        Some(Fx { root, repo_url, wc })
    }
}

fn hash(path: &Path) -> Vec<u8> {
    fs::read(path).unwrap()
}

#[test]
fn clean_working_copy_has_no_candidates() {
    let Some(fx) = Fx::new(&[("a.txt", "aaaa"), ("dir/b.txt", "bbbb")]) else { return };
    assert_eq!(candidates(&fx.wc).unwrap(), Vec::<String>::new());
}

#[test]
fn local_changes_are_candidates_and_untouched_files_are_not() {
    let files = [
        ("same.txt", "one"),
        ("edit.txt", "aaaa"),
        ("size.txt", "short"),
        ("gone.txt", "bye"),
        ("del.txt", "del"),
        ("prop.txt", "prop"),
        ("dir/keep.txt", "keep"),
        ("conf.txt", "line\n"),
    ];
    let Some(fx) = Fx::new(&files) else { return };
    let wc = &fx.wc;

    // Same size, other content, later mtime.
    fs::write(wc.join("edit.txt"), "bbbb").unwrap();
    File::options().write(true).open(wc.join("edit.txt")).unwrap()
        .set_modified(SystemTime::now() + Duration::from_secs(5)).unwrap();
    // Other size.
    fs::write(wc.join("size.txt"), "much longer content").unwrap();
    // Structure changes through svn.
    svn(&["delete", "del.txt"], wc);
    fs::write(wc.join("new.txt"), "new").unwrap();
    svn(&["add", "new.txt"], wc);
    svn(&["propset", "svn:eol-style", "native", "prop.txt"], wc);
    // A conflict.
    let wc2 = fx.root.join("wc2");
    svn(&["checkout", &fx.repo_url, wc2.to_str().unwrap()], &fx.root);
    fs::write(wc2.join("conf.txt"), "theirs\n").unwrap();
    svn(&["commit", "-m", "theirs"], &wc2);
    fs::write(wc.join("conf.txt"), "mine\n").unwrap();
    svn(&["update", "--accept", "postpone"], wc);
    // Gone from disk (after the update, which would bring it back).
    fs::remove_file(wc.join("gone.txt")).unwrap();

    let got = candidates(wc).unwrap();
    for want in ["edit.txt", "size.txt", "gone.txt", "del.txt", "new.txt", "prop.txt", "conf.txt"] {
        assert!(got.iter().any(|p| p == want), "{want} missing from {got:?}");
    }
    for not in ["same.txt", "dir/keep.txt"] {
        assert!(!got.iter().any(|p| p == not), "{not} wrongly in {got:?}");
    }
}

#[test]
fn other_format_is_unsupported() {
    let dir = tempfile::tempdir().unwrap();
    fs::create_dir(dir.path().join(".svn")).unwrap();
    {
        let conn = Connection::open(dir.path().join(".svn").join("wc.db")).unwrap();
        conn.execute_batch("PRAGMA user_version = 30; CREATE TABLE NODES (x);").unwrap();
    }
    assert!(matches!(candidates(dir.path()), Err(WcdbError::Unsupported(_))));
    // No wc.db at all.
    let empty = tempfile::tempdir().unwrap();
    assert!(matches!(candidates(empty.path()), Err(WcdbError::Unsupported(_))));
}

#[test]
fn reading_leaves_wc_db_untouched() {
    let Some(fx) = Fx::new(&[("a.txt", "aaaa"), ("b.txt", "bbbb")]) else { return };
    fs::write(fx.wc.join("a.txt"), "xxxxxx").unwrap();
    let db = fx.wc.join(".svn").join("wc.db");
    let before = (hash(&db), fs::metadata(&db).unwrap().modified().unwrap());
    let names: Vec<_> = fs::read_dir(fx.wc.join(".svn")).unwrap().map(|e| e.unwrap().file_name()).collect();
    for _ in 0..3 {
        candidates(&fx.wc).unwrap();
    }
    let after = (hash(&db), fs::metadata(&db).unwrap().modified().unwrap());
    assert!(before == after, "wc.db changed");
    let names_after: Vec<_> = fs::read_dir(fx.wc.join(".svn")).unwrap().map(|e| e.unwrap().file_name()).collect();
    assert_eq!(names.len(), names_after.len());
}

#[test]
fn too_many_candidates() {
    let Some(fx) = Fx::new(&[("a.txt", "a")]) else { return };
    // Many local adds: every one is a candidate.
    let dir = fx.wc.join("many");
    fs::create_dir(&dir).unwrap();
    for i in 0..(MAX_CANDIDATES + 10) {
        fs::write(dir.join(format!("f{i}.txt")), "x").unwrap();
    }
    svn(&["add", "--force", "many"], &fx.wc);
    assert_eq!(candidates(&fx.wc), Err(WcdbError::TooMany));
}

/// 20 000 files: candidates + targeted status against the full status. Run by hand:
/// `cargo test --release wcdb::tests::perf -- --ignored --nocapture`
#[tokio::test]
#[ignore]
async fn perf_20k() {
    let Some(fx) = Fx::new(&[("a.txt", "a")]) else { return };
    let wc = &fx.wc;
    for d in 0..200 {
        let dir = wc.join(format!("d{d:03}"));
        fs::create_dir(&dir).unwrap();
        for i in 0..100 {
            fs::write(dir.join(format!("f{i:03}.txt")), format!("content {d} {i}\n")).unwrap();
        }
    }
    svn(&["add", "--force", "."], wc);
    svn(&["commit", "-m", "bulk"], wc);
    svn(&["update"], wc);
    for i in 0..3 {
        fs::write(wc.join(format!("d00{i}/f00{i}.txt")), format!("changed {i}\n")).unwrap();
    }
    fs::write(wc.join("untracked.txt"), "u").unwrap();

    let t = Instant::now();
    let cands = candidates(wc).unwrap();
    let t_cand = t.elapsed();
    let items = crate::svn::operations::status_targets(wc.to_str().unwrap(), &cands).await.unwrap();
    let t_fast = t.elapsed();
    let t = Instant::now();
    let full = crate::svn::operations::status(wc.to_str().unwrap()).await.unwrap();
    let t_full = t.elapsed();
    eprintln!(
        "files 20000: candidates {} in {t_cand:?}; with targeted status {t_fast:?} ({} items); full status {t_full:?} ({} items)",
        cands.len(),
        items.len(),
        full.len()
    );
    assert_eq!(items.len(), 3);
    assert_eq!(full.len(), 4);
}
