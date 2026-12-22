// Export and import with a real svnadmin in temp directories.

use std::path::Path;
use std::process::Command;

use super::dump::{self, DumpParams, LoadParams, Problem};
use super::env::test_support::{env_in, free_port};
use super::env::{file_url, Env};
use super::repos;
use crate::svn::error::ErrorKind;

fn tool(name: &str) -> String {
    super::tools::find(&super::node::LocalNode::new(), name, false).unwrap_or_else(|| panic!("{name} is needed")).path
}

fn run(name: &str, args: &[&str]) -> String {
    let out = Command::new(tool(name)).env("LC_ALL", "en_US.UTF-8").args(args).output().unwrap();
    assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
    String::from_utf8_lossy(&out.stdout).into_owned()
}

/// `proj` with the standard layout, a file of `size` bytes (r2) and a change to it (r3).
pub(super) fn seed(env: &Env, work: &Path, size: usize) {
    repos::create(env, "proj", true).unwrap();
    let url = file_url(&env.repo_path("proj"));
    let file = work.join("seed.bin");
    let mut x = 1u32;
    let data: Vec<u8> = (0..size)
        .map(|_| {
            x = x.wrapping_mul(1_103_515_245).wrapping_add(12345);
            (x >> 16) as u8
        })
        .collect();
    std::fs::write(&file, &data).unwrap();
    run("svnmucc", &["--non-interactive", "-m", "添加文件", "put", file.to_str().unwrap(), &format!("{url}/trunk/中文.bin")]);
    std::fs::write(&file, "v2\n").unwrap();
    run("svnmucc", &["--non-interactive", "-m", "change", "put", file.to_str().unwrap(), &format!("{url}/trunk/中文.bin")]);
}

/// Same versions, log, file content and UUID.
pub(super) fn assert_same(env: &Env, a: &str, b: &str) {
    let of = |repo: &str| {
        let path = env.repo_path(repo).to_string_lossy().into_owned();
        let url = file_url(&env.repo_path(repo));
        let log: Vec<String> = (1..=3).map(|r| run("svnlook", &["log", "-r", &r.to_string(), &path])).collect();
        let old = Command::new(tool("svn")).args(["cat", "-r", "2", &format!("{url}/trunk/%E4%B8%AD%E6%96%87.bin@2")]).output().unwrap();
        assert!(old.status.success());
        (run("svnlook", &["youngest", &path]), log, old.stdout, run("svnlook", &["uuid", &path]))
    };
    assert_eq!(of(a), of(b));
}

pub(super) fn partials(dir: &Path) -> Vec<String> {
    std::fs::read_dir(dir)
        .unwrap()
        .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
        .filter(|n| n.ends_with(".partial"))
        .collect()
}

#[test]
fn a_file_of_the_users_named_partial_is_left_alone() {
    let dir = tempfile::tempdir().unwrap();
    let env = env_in(dir.path(), free_port());
    seed(&env, dir.path(), 100);
    let mut cfg = env.cfg.clone();
    cfg.id = "partial-test".into();
    let env = Env::new(env.node.clone(), cfg);
    let file = dir.path().join("a.dump");
    let theirs = dir.path().join("a.dump.partial");
    std::fs::write(&theirs, "mine").unwrap();
    dump::dump(&env, &dump_params(&file), &mut |_| {}).unwrap();
    let e = dump::dump(&env, &DumpParams { overwrite: true, ..dump_params(&file) }, &mut |p| {
        if p.phase == "start" {
            dump::cancel("partial-test", "proj");
        }
    })
    .unwrap_err();
    assert_eq!(e.kind, ErrorKind::Cancelled);
    assert_eq!(std::fs::read_to_string(&theirs).unwrap(), "mine");
    assert_eq!(partials(dir.path()), vec!["a.dump.partial".to_string()]);
}

#[test]
fn a_file_can_be_looked_at_before_importing() {
    let dir = tempfile::tempdir().unwrap();
    let env = env_in(dir.path(), free_port());
    seed(&env, dir.path(), 100);
    let file = dir.path().join("full.dump");
    dump::dump(&env, &dump_params(&file), &mut |_| {}).unwrap();
    let check = |path: &Path| dump::load_check(&env, "local", path.to_str().unwrap());
    let ok = check(&file).unwrap();
    let uuid = repos::info(&env, "proj").unwrap().summary.uuid;
    assert_eq!((ok.first_revision, ok.uuid, ok.format, ok.problem), (Some(0), uuid, Some(2), None));
    assert_eq!(ok.bytes, std::fs::metadata(&file).unwrap().len());
    assert!(ok.message.is_none());

    let repo = env.repo_path("proj").to_string_lossy().into_owned();
    let incremental = Command::new(tool("svnadmin")).args(["dump", "-q", "--incremental", "-r", "3:3", &repo]).output().unwrap().stdout;
    let inc = dir.path().join("inc");
    std::fs::write(&inc, incremental).unwrap();
    let found = check(&inc).unwrap();
    assert_eq!((found.first_revision, found.problem), (Some(3), Some(Problem::Incremental)));

    let other = dir.path().join("other");
    for (content, problem, name) in [
        (&b"\x1f\x8b\x08"[..], Problem::Compressed, "gzip"),
        (b"PK\x03\x04rest", Problem::Compressed, "zip"),
        (b"BZh91AY", Problem::Compressed, "bzip2"),
        (b"\xfd7zXZ\x00", Problem::Compressed, "xz"),
        (b"\x28\xb5\x2f\xfd", Problem::Compressed, "zstd"),
        (b"hello", Problem::NotDump, "svnadmin"),
        (b"", Problem::NotDump, "svnadmin"),
    ] {
        std::fs::write(&other, content).unwrap();
        let found = check(&other).unwrap();
        assert_eq!(found.problem, Some(problem));
        assert!(found.message.unwrap().contains(name), "{name}");
    }
    assert_eq!(check(&dir.path().join("none")).unwrap_err().kind, ErrorKind::NotFound);
    assert_eq!(check(dir.path()).unwrap_err().kind, ErrorKind::NotFound);
}

fn dump_params(path: &Path) -> DumpParams {
    DumpParams { repo: "proj".into(), target: "local".into(), path: path.to_string_lossy().into_owned(), from: None, to: None, deltas: false, overwrite: false }
}

fn load_params(repo: &str, path: &Path) -> LoadParams {
    LoadParams { repo: repo.into(), source: "local".into(), path: path.to_string_lossy().into_owned(), new_uuid: false, bypass_prop_validation: false }
}

#[test]
fn a_dump_loads_into_a_new_repository_with_the_same_history() {
    let dir = tempfile::tempdir().unwrap();
    let env = env_in(dir.path(), free_port());
    seed(&env, dir.path(), 300_000);
    let file = dir.path().join("proj.dump");
    std::fs::write(env.repo_path("proj").join("hooks/pre-commit"), "#!/bin/sh\n# HOOK-ONLY-TEXT\n").unwrap();
    let mut phases = Vec::new();
    let done = dump::dump(&env, &dump_params(&file), &mut |p| phases.push((p.phase, p.revision, p.bytes))).unwrap();
    assert_eq!((done.revision_from, done.revision_to), (0, 3));
    assert_eq!(done.bytes, std::fs::metadata(&file).unwrap().len());
    assert_eq!(phases.first().map(|p| p.0), Some("start"));
    assert_eq!(phases.last(), Some(&("done", 3, done.bytes)));
    assert_eq!(partials(dir.path()), Vec::<String>::new());
    let text = String::from_utf8_lossy(&std::fs::read(&file).unwrap()).into_owned();
    assert!(!text.contains("HOOK-ONLY-TEXT") && !text.contains("password-db"), "no hooks, no conf");
    let jobs = dump::status("local");
    assert!(jobs.iter().any(|j| j.repo == "proj" && !j.running && j.result.is_some() && j.path == done.path));

    // An existing file is kept unless overwriting is allowed.
    let e = dump::dump(&env, &dump_params(&file), &mut |_| {}).unwrap_err();
    assert_eq!(e.kind, ErrorKind::DuplicateName);
    dump::dump(&env, &DumpParams { overwrite: true, deltas: true, ..dump_params(&file) }, &mut |_| {}).unwrap();

    let loaded = dump::load(&env, &load_params("copy", &file), &mut |_| {}).unwrap();
    assert_eq!(loaded.repo.youngest, Some(3));
    assert_same(&env, "proj", "copy");
    assert!(!env.repo_path("copy").join("opensvn-load-marker").exists());
    assert!(repos::info(&env, "copy").unwrap().password_db.is_some(), "conf like a new repository");
    let fresh = dump::load(&env, &LoadParams { new_uuid: true, ..load_params("fresh", &file) }, &mut |_| {}).unwrap();
    assert_ne!(fresh.repo.uuid, loaded.repo.uuid);
    // A name that is taken is refused and the repository stays.
    let e = dump::load(&env, &load_params("copy", &file), &mut |_| {}).unwrap_err();
    assert_eq!(e.kind, ErrorKind::DuplicateName);
    assert_same(&env, "proj", "copy");

    // A range without --incremental holds the whole tree of its first version, so it loads alone.
    let part = dir.path().join("part.dump");
    let done = dump::dump(&env, &DumpParams { from: Some(2), to: Some(3), ..dump_params(&part) }, &mut |_| {}).unwrap();
    assert_eq!((done.revision_from, done.revision_to), (2, 3));
    dump::load(&env, &load_params("part", &part), &mut |_| {}).unwrap();
    assert!(dump::dump(&env, &DumpParams { from: Some(3), to: Some(9), ..dump_params(&dir.path().join("x")) }, &mut |_| {}).is_err());
}

#[test]
fn files_that_cannot_be_loaded_are_told_apart_and_nothing_is_created() {
    let dir = tempfile::tempdir().unwrap();
    let env = env_in(dir.path(), free_port());
    seed(&env, dir.path(), 100);
    let repo = env.repo_path("proj").to_string_lossy().into_owned();
    let incremental = Command::new(tool("svnadmin")).args(["dump", "-q", "--incremental", "-r", "3:3", &repo]).output().unwrap().stdout;
    for (name, content, why) in [
        ("zip", vec![0x1f, 0x8b, 8, 0], "gzip"),
        ("text", b"hello\n".to_vec(), "不是 svnadmin"),
        ("inc", incremental, "增量导出"),
    ] {
        let file = dir.path().join(name);
        std::fs::write(&file, content).unwrap();
        let e = dump::load(&env, &load_params("new", &file), &mut |_| {}).unwrap_err();
        assert!(e.kind == ErrorKind::InvalidValue && e.message.contains(why), "{name}: {e:?}");
        assert!(!env.repo_path("new").exists());
    }
}

/// A one-revision dump whose log message has a CR LF.
fn crlf_dump() -> Vec<u8> {
    let props = "K 7\nsvn:log\nV 4\na\r\nb\nPROPS-END\n";
    format!(
        "SVN-fs-dump-format-version: 2\n\nRevision-number: 1\nProp-content-length: {n}\nContent-length: {n}\n\n{props}\n",
        n = props.len()
    )
    .into_bytes()
}

#[test]
fn bad_properties_have_their_own_error_and_a_failed_import_removes_its_repository() {
    let dir = tempfile::tempdir().unwrap();
    let env = env_in(dir.path(), free_port());
    repos::create(&env, "keep", false).unwrap();
    let file = dir.path().join("crlf.dump");
    std::fs::write(&file, crlf_dump()).unwrap();
    let e = dump::load(&env, &load_params("new", &file), &mut |_| {}).unwrap_err();
    assert_eq!(e.kind, ErrorKind::LoadPropInvalid, "{e:?}");
    assert!(!env.repo_path("new").exists() && env.repo_path("keep").exists());
    assert!(dump::status("local").iter().any(|j| j.repo == "new" && !j.running && j.error.is_some()));
    dump::load(&env, &LoadParams { bypass_prop_validation: true, ..load_params("new", &file) }, &mut |_| {}).unwrap();
    assert_eq!(repos::info(&env, "new").unwrap().summary.youngest, Some(1));
}

#[test]
fn cancelling_leaves_no_file_and_no_repository() {
    let dir = tempfile::tempdir().unwrap();
    let env = env_in(dir.path(), free_port());
    seed(&env, dir.path(), 8 << 20);
    let file = dir.path().join("all.dump");
    dump::dump(&env, &dump_params(&file), &mut |_| {}).unwrap();

    // Cancel as soon as the job starts; the job registry is shared, so a node id of its own.
    let mut cfg = env.cfg.clone();
    cfg.id = "cancel-test".into();
    let env = Env::new(env.node.clone(), cfg);
    let out = dir.path().join("cancelled.dump");
    let e = dump::dump(&env, &dump_params(&out), &mut |p| {
        if p.phase == "start" {
            assert!(super::repos::delete(&env, "proj", "proj", false).is_err(), "busy while exporting");
            assert!(dump::cancel("cancel-test", "proj"));
        }
    })
    .unwrap_err();
    assert_eq!(e.kind, ErrorKind::Cancelled);
    assert!(!out.exists() && partials(dir.path()).is_empty());

    let e = dump::load(&env, &load_params("half", &file), &mut |p| {
        if p.phase == "start" {
            assert!(dump::cancel("cancel-test", "half"));
        }
    })
    .unwrap_err();
    assert_eq!(e.kind, ErrorKind::Cancelled);
    assert!(!env.repo_path("half").exists());
    assert!(!dump::cancel("cancel-test", "half"));
}
