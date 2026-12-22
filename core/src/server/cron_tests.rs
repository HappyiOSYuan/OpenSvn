// The scheduled backup on a server: the real script (run by sh, and dash when present) against
// real repositories in temp directories, and a fake `crontab` that keeps its table in a file.

use std::path::{Path, PathBuf};
use std::process::Command;

use super::backup;
use super::cron::{self, Plan};
use super::env::test_support::{env_in, free_port};
use super::env::Env;
use super::repos;
use super::svnserve::Manager;
use crate::svn::error::ErrorKind;

/// A `crontab` whose table is a file; `deny`, `fail-read` and `fail-write` make it refuse.
pub(super) fn fake_crontab(dir: &Path) -> String {
    let script = r#"#!/bin/sh
D="${0%/*}"
if [ -f "$D/deny" ]; then echo "You (x) are not allowed to use this program (crontab)" >&2; exit 1; fi
if [ "$1" = -l ]; then
  if [ -f "$D/fail-read" ]; then echo "crontab: cannot open spool: Input/output error" >&2; exit 1; fi
  if [ -f "$D/table" ]; then cat "$D/table"; exit 0; fi
  echo "crontab: no crontab for x" >&2
  exit 1
fi
if [ -f "$D/fail-write" ]; then echo "crontab: cannot write" >&2; exit 1; fi
ls -l "$1" | cut -c1-10 > "$D/new-mode"
cp "$1" "$D/table"
"#;
    let path = dir.join("crontab");
    std::fs::write(&path, script).unwrap();
    use std::os::unix::fs::PermissionsExt;
    std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).unwrap();
    path.to_string_lossy().into_owned()
}

struct Fixture {
    dir: tempfile::TempDir,
    env: Env,
    crontab: String,
}

impl Fixture {
    fn table(&self) -> Option<Vec<u8>> {
        std::fs::read(self.dir.path().join("table")).ok()
    }
    fn set_table(&self, text: &[u8]) {
        std::fs::write(self.dir.path().join("table"), text).unwrap();
    }
    fn flag(&self, name: &str) {
        std::fs::write(self.dir.path().join(name), "").unwrap();
    }
    fn unflag(&self, name: &str) {
        std::fs::remove_file(self.dir.path().join(name)).unwrap();
    }
    fn state(&self) -> PathBuf {
        self.env.backup_root().join(".opensvn")
    }
    fn script(&self, shell: &str) -> std::process::Output {
        // An almost empty environment, as cron gives.
        Command::new(shell).arg(self.state().join("backup.sh")).env_clear().output().unwrap()
    }
}

fn fixture_in(sub: &str) -> Fixture {
    let dir = tempfile::tempdir().unwrap();
    let base = dir.path().join(sub);
    std::fs::create_dir_all(&base).unwrap();
    let env = env_in(&base, free_port());
    std::fs::create_dir_all(env.root()).unwrap();
    let crontab = fake_crontab(dir.path());
    Fixture { dir, env, crontab }
}

fn plan(keep: u32) -> Plan {
    Plan { time: "03:30".into(), weekdays: vec![5, 1, 1], keep }
}

const OTHERS: &[u8] = b"MAILTO=a@b\n# mine \xc4\xe3\n*/5 * * * * /usr/bin/true   \n\n0 1 * * * echo 100\\%";

#[test]
fn the_crontab_keeps_every_other_line_and_is_never_emptied_by_a_failure() {
    let f = fixture_in("plain");
    // Empty crontab.
    let status = cron::get(&f.env, &f.crontab).unwrap();
    assert!(!status.installed && status.cron.available && status.cron.allowed);
    assert!(cron::app_may_run(&f.env, &f.crontab));
    let preview = cron::preview(&f.env, &f.crontab, &plan(7)).unwrap();
    assert_eq!(preview.crontab_before, "");
    assert!(preview.crontab_after.contains("\n30 3 * * 1,5 /bin/sh '"), "{}", preview.crontab_after);
    assert!(f.table().is_none(), "a preview writes nothing");

    // Other people's lines, no newline at the end, bytes that are not UTF-8.
    f.set_table(OTHERS);
    let status = cron::save(&f.env, &f.crontab, &plan(7)).unwrap();
    assert!(status.installed && !status.stale, "{status:?}");
    assert_eq!((status.time.as_deref(), status.weekdays.clone(), status.keep), (Some("03:30"), vec![1, 5], Some(7)));
    assert!(status.next_run.unwrap() > status.timezone.now && !status.missed);
    assert!(!cron::app_may_run(&f.env, &f.crontab));
    let first = f.table().unwrap();
    assert!(first.starts_with(OTHERS) && first[OTHERS.len()] == b'\n');

    // Saving again replaces our lines, it does not add a second pair.
    cron::save(&f.env, &f.crontab, &Plan { time: "04:00".into(), weekdays: vec![], keep: 3 }).unwrap();
    let again = String::from_utf8_lossy(&f.table().unwrap()).into_owned();
    assert_eq!(again.matches("# OPENSVN-BACKUP root=").count(), 1);
    assert!(again.contains("\n0 4 * * * /bin/sh "));
    // The old content was kept.
    assert!(std::fs::read_dir(f.state()).unwrap().any(|e| e.unwrap().file_name().to_string_lossy().starts_with("crontab.before-")));

    // Read fails: nothing is written. Write fails: the table stays.
    let before = f.table().unwrap();
    f.flag("fail-read");
    for e in [cron::save(&f.env, &f.crontab, &plan(7)).unwrap_err(), cron::remove(&f.env, &f.crontab).unwrap_err()] {
        assert!(e.message.contains("读取 crontab 失败"), "{}", e.message);
    }
    assert!(cron::get(&f.env, &f.crontab).is_err());
    assert!(!cron::app_may_run(&f.env, &f.crontab), "unknown: the app stays out");
    assert_eq!(f.table().unwrap(), before);
    f.unflag("fail-read");
    f.flag("fail-write");
    assert!(cron::save(&f.env, &f.crontab, &plan(7)).unwrap_err().message.contains("写入 crontab 失败"));
    assert_eq!(f.table().unwrap(), before);
    f.unflag("fail-write");

    // Not allowed, or no crontab command.
    f.flag("deny");
    let status = cron::get(&f.env, &f.crontab).unwrap();
    assert!(!status.cron.allowed && status.cron.reason.unwrap().contains("不允许"));
    assert!(cron::save(&f.env, &f.crontab, &plan(7)).is_err());
    f.unflag("deny");
    let missing = cron::get(&f.env, cron::CRONTAB).unwrap();
    assert!(!missing.cron.available && missing.cron.reason.unwrap().contains("没有 crontab 命令"));

    // Another node's schedule (other root and backup folder) is not touched by removing ours.
    let mut other_cfg = f.env.cfg.clone();
    other_cfg.root = f.dir.path().join("other-root").to_string_lossy().into_owned();
    other_cfg.backup_dir = f.dir.path().join("other-backups").to_string_lossy().into_owned();
    std::fs::create_dir_all(&other_cfg.root).unwrap();
    let other = Env::new(f.env.node.clone(), other_cfg);
    cron::save(&other, &f.crontab, &plan(1)).unwrap();
    std::fs::write(f.state().join("backup.log"), "kept\n").unwrap();
    let status = cron::remove(&f.env, &f.crontab).unwrap();
    assert!(!status.installed);
    assert!(!f.state().join("backup.sh").exists() && !f.state().join("backup.conf").exists());
    assert_eq!(cron::log(&f.env, &f.crontab).unwrap(), "kept\n");
    assert!(cron::get(&other, &f.crontab).unwrap().installed);
    cron::remove(&other, &f.crontab).unwrap();
    let mut expected = OTHERS.to_vec();
    expected.push(b'\n');
    assert_eq!(f.table().unwrap(), expected);
}

#[test]
fn changed_settings_make_the_installed_schedule_stale() {
    let f = fixture_in("plain");
    cron::save(&f.env, &f.crontab, &plan(7)).unwrap();
    let mut cfg = f.env.cfg.clone();
    cfg.backup_dir = f.dir.path().join("moved").to_string_lossy().into_owned();
    let moved = Env::new(f.env.node.clone(), cfg);
    let status = cron::get(&moved, &f.crontab).unwrap();
    assert!(status.installed && status.stale && status.stale_reasons.contains(&"备份目录变了".to_string()), "{status:?}");
    let mut cfg = f.env.cfg.clone();
    cfg.root = f.dir.path().join("new-root").to_string_lossy().into_owned();
    let rerooted = Env::new(f.env.node.clone(), cfg);
    let status = cron::get(&rerooted, &f.crontab).unwrap();
    assert!(status.installed && status.stale_reasons.contains(&"仓库根目录变了".to_string()), "{status:?}");
    std::fs::write(f.state().join("backup.sh"), "#!/bin/sh\n# old\n").unwrap();
    assert!(cron::get(&f.env, &f.crontab).unwrap().stale_reasons.contains(&"脚本有新版本或被改过".to_string()));
    // A commented out line is not an installed schedule.
    let text = String::from_utf8(f.table().unwrap()).unwrap().replace("30 3 ", "#30 3 ");
    f.set_table(text.as_bytes());
    assert!(!cron::get(&f.env, &f.crontab).unwrap().installed);
    cron::remove(&f.env, &f.crontab).unwrap();
    assert_eq!(f.table().unwrap(), b"");
}

#[test]
fn crontab_copies_are_readable_by_this_account_only() {
    use std::os::unix::fs::PermissionsExt;
    let f = fixture_in("plain");
    let mode = |p: &Path| std::fs::metadata(p).unwrap().permissions().mode() & 0o777;
    // A file that is already there and open to everyone.
    let file = f.dir.path().join("old");
    std::fs::write(&file, "x").unwrap();
    std::fs::set_permissions(&file, std::fs::Permissions::from_mode(0o666)).unwrap();
    cron::write_private(&f.env, file.to_str().unwrap(), b"SECRET=1\n\xff").unwrap();
    assert_eq!(std::fs::read(&file).unwrap(), b"SECRET=1\n\xff");
    assert_eq!(mode(&file), 0o600);
    assert_eq!(std::fs::read_dir(f.dir.path()).unwrap().filter(|e| e.as_ref().unwrap().file_name().to_string_lossy().contains(".tmp.")).count(), 0);

    f.set_table(b"SECRET=1\n");
    cron::save(&f.env, &f.crontab, &plan(1)).unwrap();
    assert_eq!(std::fs::read_to_string(f.dir.path().join("new-mode")).unwrap().trim(), "-rw-------");
    let copies: Vec<_> = std::fs::read_dir(f.state())
        .unwrap()
        .map(|e| e.unwrap())
        .filter(|e| e.file_name().to_string_lossy().starts_with("crontab."))
        .collect();
    assert!(!copies.is_empty());
    assert!(copies.iter().all(|e| mode(&e.path()) == 0o600));
}

fn shells() -> Vec<&'static str> {
    ["/bin/sh", "/bin/dash"].into_iter().filter(|s| Path::new(s).exists()).collect()
}

#[test]
fn the_script_backs_up_every_repository_in_the_format_the_list_reads() {
    for shell in shells() {
        // Spaces, quotes, `%` and Chinese in the paths.
        let f = fixture_in("备份 it's 100% 目录");
        repos::create(&f.env, "a", false).unwrap();
        repos::create(&f.env, "b.2", false).unwrap();
        cron::save(&f.env, &f.crontab, &plan(2)).unwrap();
        assert!(String::from_utf8_lossy(&f.table().unwrap()).contains("100\\%"));
        let manual = backup::create(&f.env, "a", "manual", &|_| {}).unwrap();
        // Left over from a run that was killed outright.
        let partial = f.env.backup_root().join("a/.partial-20200101-000000");
        std::fs::create_dir_all(&partial).unwrap();
        for _ in 0..4 {
            let out = f.script(shell);
            assert!(out.status.success(), "{shell}: {} {}", String::from_utf8_lossy(&out.stdout), String::from_utf8_lossy(&out.stderr));
        }
        assert!(!partial.exists());
        assert!(!f.state().join("lock").exists());
        let list = backup::list(&f.env, Some("a")).unwrap();
        let scheduled: Vec<_> = list.iter().filter(|b| b.how == "scheduled").collect();
        assert_eq!(scheduled.len(), 2, "{shell}: keep 2: {list:?}");
        assert!(scheduled.iter().all(|b| b.ok && b.revision == Some(0) && b.size_bytes > 0 && b.time.is_some()));
        assert!(list.iter().any(|b| b.id == manual.id && b.how == "manual"), "manual backups stay");
        assert_eq!(backup::list(&f.env, Some("b.2")).unwrap().len(), 2);
        let status = cron::get(&f.env, &f.crontab).unwrap();
        let last = status.last_run.unwrap();
        assert!(last.finished.is_some() && last.trigger == "cron" && last.repos.len() == 2 && last.repos.iter().all(|r| r.ok));
        assert!(!status.running && !status.missed);

        // One broken repository does not stop the others; the reason is kept.
        std::fs::remove_file(f.env.repo_path("a").join("db/format")).unwrap();
        std::fs::write(f.env.repo_path("a").join("db/format"), "999\n").unwrap();
        let out = f.script(shell);
        assert_eq!(out.status.code(), Some(1));
        let last = cron::get(&f.env, &f.crontab).unwrap().last_run.unwrap();
        assert!(!last.repos[0].ok && last.repos[0].error.as_deref().unwrap().contains("999"), "{last:?}");
        assert!(last.repos[1].ok);
        let list = backup::list(&f.env, Some("a")).unwrap();
        assert!(!list[0].ok && list[0].error.is_some());
        assert_eq!(list.iter().filter(|b| b.how == "scheduled" && b.ok).count(), 2, "a failure prunes nothing");
        assert!(cron::log(&f.env, &f.crontab).unwrap().contains("仓库 a 备份没有完成"));
    }
}

#[test]
fn the_lock_the_stale_lock_and_the_hold_are_respected() {
    let f = fixture_in("plain");
    repos::create(&f.env, "a", false).unwrap();
    cron::save(&f.env, &f.crontab, &plan(0)).unwrap();
    let lock = f.state().join("lock");

    // A live run (a process whose command line names backup.sh).
    let mut other = Command::new("/bin/sh").args(["-c", "sleep 30; true", "backup.sh"]).spawn().unwrap();
    std::fs::create_dir(&lock).unwrap();
    std::fs::write(lock.join("pid"), other.id().to_string()).unwrap();
    std::fs::write(lock.join("repo"), "a\n").unwrap();
    assert_eq!(f.script("/bin/sh").status.code(), Some(3));
    let status = cron::get(&f.env, &f.crontab).unwrap();
    assert!(status.running && status.running_repo.as_deref() == Some("a"));
    let id = "20200101-000000";
    std::fs::create_dir_all(f.env.backup_root().join("a").join(id).join("db")).unwrap();
    std::fs::write(f.env.backup_root().join("a").join(id).join("format"), "5\n").unwrap();
    let e = backup::restore(&f.env, &Manager::new(), "a", id, "a", &|_| {}).unwrap_err();
    assert!(e.kind == ErrorKind::ServerBusy && e.message.contains("定时备份正在备份"), "{e:?}");
    let e = repos::delete(&f.env, "a", "a", false).unwrap_err();
    assert_eq!(e.kind, ErrorKind::ServerBusy);
    assert!(!f.state().join("hold-a").exists());
    other.kill().unwrap();
    other.wait().unwrap();

    // The process is gone: the lock is old news.
    assert!(f.script("/bin/sh").status.success());
    assert!(!lock.exists());

    // Held by a restore or delete in progress: skipped.
    let hold = cron::hold(&f.env, "a", "删除").unwrap();
    assert_eq!(f.script("/bin/sh").status.code(), Some(1));
    assert!(cron::get(&f.env, &f.crontab).unwrap().last_run.unwrap().repos[0].error.as_deref().unwrap().contains("跳过"));
    drop(hold);
    assert!(f.script("/bin/sh").status.success());
}

#[test]
fn an_interrupted_run_leaves_nothing_that_looks_complete() {
    for shell in shells() {
        let f = fixture_in("plain");
        repos::create(&f.env, "a", false).unwrap();
        cron::save(&f.env, &f.crontab, &plan(7)).unwrap();
        // An svnadmin that starts a copy and then hangs.
        let slow = f.dir.path().join("slow-svnadmin");
        std::fs::write(&slow, "#!/bin/sh\nmkdir -p \"$3/db\"; echo 5 > \"$3/format\"; echo $$ > \"$0.pid\"; exec sleep 30\n").unwrap();
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&slow, std::fs::Permissions::from_mode(0o755)).unwrap();
        let conf = std::fs::read_to_string(f.state().join("backup.conf")).unwrap();
        let conf: String = conf
            .lines()
            .map(|l| if l.starts_with("SVNADMIN=") { format!("SVNADMIN='{}'\n", slow.display()) } else { format!("{l}\n") })
            .collect();
        std::fs::write(f.state().join("backup.conf"), conf).unwrap();
        let mut child = Command::new(shell).arg(f.state().join("backup.sh")).arg("manual").stdout(std::process::Stdio::null()).spawn().unwrap();
        let pid_file = f.dir.path().join("slow-svnadmin.pid");
        for _ in 0..200 {
            if pid_file.exists() {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(50));
        }
        let pid = std::fs::read_to_string(&pid_file).unwrap().trim().to_string();
        assert!(Command::new("kill").arg(child.id().to_string()).status().unwrap().success());
        assert_eq!(child.wait().unwrap().code(), Some(4), "{shell}");
        assert!(!Command::new("kill").args(["-0", &pid]).output().unwrap().status.success(), "the copy was ended too");
        assert_eq!(std::fs::read_dir(f.env.backup_root().join("a")).unwrap().count(), 0, "{shell}");
        assert!(!f.state().join("lock").exists());
        let last = cron::get(&f.env, &f.crontab).unwrap().last_run.unwrap();
        assert!(last.finished.is_some() && last.repos[0].error.as_deref().unwrap().contains("中断"), "{last:?}");
    }
}

#[test]
fn next_and_missed_runs_are_counted_in_server_time() {
    // 2026-12-21 is a Monday; the server is at +0800.
    let offset = 8 * 3600;
    let at = |d, h, m| cron::wall(2026, 12, d, h, m) - offset;
    let weekly = Plan { time: "03:00".into(), weekdays: vec![1], keep: 0 };
    assert_eq!(cron::occurrences_for_test(&weekly, at(21, 2, 0), offset), (Some(at(21, 3, 0)), Some(at(14, 3, 0))));
    assert_eq!(cron::occurrences_for_test(&weekly, at(21, 3, 5), offset), (Some(at(28, 3, 0)), Some(at(14, 3, 0))));
    assert_eq!(cron::occurrences_for_test(&weekly, at(21, 3, 11), offset).1, Some(at(21, 3, 0)));
}

/// Every reason the script puts into a result file has to be in the table of `known_reason`.
#[test]
fn every_reason_of_the_script_is_known() {
    let script = cron::script_text();
    let han = |s: &str| s.chars().any(|c| ('\u{4e00}'..='\u{9fff}').contains(&c));
    let mut reasons = Vec::new();
    for line in script.lines().map(str::trim) {
        // The calls that write a reason: `failed`, `record`, `json_str` and the `REASON` they pass on.
        let writes = ["failed ", "record ", "if ! record ", "FATAL=$(json_str ", "[ -n \"$REASON\" ] || REASON="];
        if !writes.iter().any(|w| line.starts_with(w)) {
            continue;
        }
        reasons.extend(line.split('"').filter(|part| han(part)).map(str::to_string));
    }
    assert!(reasons.len() >= 7, "{reasons:?}");
    for reason in reasons {
        let written = ["$OUT", "$ST", "$ROOT"].iter().fold(reason.clone(), |s, v| s.replace(v, "x"));
        assert_eq!(cron::known_reason(&written).as_deref(), Some(written.as_str()), "{reason}");
    }
    assert_eq!(cron::known_reason("svnadmin: E000013: Can't open file"), None);
}
