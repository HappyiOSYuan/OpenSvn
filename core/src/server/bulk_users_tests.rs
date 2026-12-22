// Bulk import: the text formats, the preview, one write each with rollback, a real svnserve.

use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::AtomicBool;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use serde_json::json;

use super::bulk_users::{self, ApplyParams, Existing, ImportPreview, Status};
use super::env::test_support::{env_in, free_port};
use super::env::Env;
use super::node::{DirEntry, LocalNode, Node, NodeResult, RunOutput, Streams};
use super::svnserve::Manager;
use super::{authz, notes, repos, users};
use crate::svn::error::{CommandError, ErrorKind};

/// `svn ls` with its own configuration directory, so the user's saved logins stay untouched.
pub(super) fn login(env: &Env, config: &Path, repo: &str, user: &str, password: &str) -> (bool, String) {
    let svn = super::tools::find(&LocalNode::new(), "svn", false).expect("svn is needed for these tests").path;
    let out = Command::new(svn)
        .env("LC_ALL", if cfg!(target_os = "macos") { "en_US.UTF-8" } else { "C.UTF-8" })
        .args(["--non-interactive", "--no-auth-cache", "--config-dir"])
        .arg(config)
        .args(["--username", user, "--password", password, "ls"])
        .arg(format!("svn://127.0.0.1:{}/{repo}", env.cfg.port))
        .output()
        .unwrap();
    (out.status.success(), String::from_utf8_lossy(&out.stderr).into_owned())
}

fn fixture() -> (tempfile::TempDir, Env) {
    let dir = tempfile::tempdir().unwrap();
    let env = env_in(dir.path(), free_port());
    repos::create(&env, "proj", false).unwrap();
    (dir, env)
}

fn params(text: &str, preview: &ImportPreview) -> ApplyParams {
    ApplyParams {
        node: "local".into(),
        text: text.into(),
        passwd_sha256: preview.passwd_sha256.clone(),
        authz_sha256: preview.authz_sha256.clone(),
        existing: Existing::Skip,
        skip_invalid: false,
    }
}

fn import(env: &Env, text: &str) -> Result<bulk_users::ImportResult, CommandError> {
    bulk_users::apply(env, &params(text, &bulk_users::preview(env, text).unwrap()))
}

fn read(env: &Env, path: &Path) -> String {
    env.read_text(path).unwrap()
}

#[test]
fn excel_paste_csv_quotes_headers_and_bom() {
    let (_dir, env) = fixture();
    // Tab separated with a Chinese header in another order, a BOM and CRLF.
    let excel = "\u{feff}备注\t用户名\t部门\t密码\t组\r\n前端, 张\tzhang.w\t研发\ta,b\tdev qa\r\n\t li.n \t\t\t\r\n\"两\t段\"\twang\t\t\"he \"\"x\"\"\"\t\r\n";
    let p = bulk_users::preview(&env, excel).unwrap();
    assert!(p.has_header);
    assert_eq!(p.ignored_columns, ["部门"]);
    assert_eq!(p.counts.new, 3, "{:?}", p.rows);
    assert_eq!((p.rows[0].line, p.rows[0].name.as_str(), p.rows[0].password), (2, "zhang.w", Some("given")));
    assert_eq!(p.rows[0].groups, ["dev", "qa"]);
    assert_eq!(p.rows[0].note, "前端, 张");
    assert_eq!((p.rows[1].name.as_str(), p.rows[1].password), ("li.n", Some("generate")));
    assert_eq!(p.new_groups, ["dev", "qa"]);
    let done = bulk_users::apply(&env, &params(excel, &p)).unwrap();
    assert_eq!(done.created[0].password, "a,b");
    assert_eq!(done.created[2].password, "he \"x\"");

    // Comma separated, quoted commas and line breaks, no header.
    let csv = "c1,\"p,w\",\"g1;g2\",\"第一行\n第二行\"\nc2\n\n,\nc3,x,g1";
    let p = bulk_users::preview(&env, csv).unwrap();
    assert!(!p.has_header);
    let lines: Vec<(usize, &str)> = p.rows.iter().map(|r| (r.line, r.name.as_str())).collect();
    assert_eq!(lines, [(1, "c1"), (3, "c2"), (6, "c3")]);
    assert_eq!(p.rows[0].note, "第一行 第二行");
    assert_eq!(p.rows[0].groups, ["g1", "g2"]);

    // One column only, with and without a title.
    assert_eq!(bulk_users::preview(&env, "username\nn1\nn2\n").unwrap().counts.new, 2);
    assert_eq!(bulk_users::preview(&env, "n1\nn2\n").unwrap().counts.new, 2);
    // An account that happens to be called `user` is not a title.
    let p = bulk_users::preview(&env, "user,secret\nn3,x\n").unwrap();
    assert!(!p.has_header && p.counts.new == 2);
}

#[test]
fn bad_lines_are_reported_without_their_passwords() {
    let (_dir, env) = fixture();
    users::add_user(&env, "Old", Some("Old-pw-1")).unwrap();
    let long_note = "x".repeat(101);
    let text = format!(
        "a1,Secret-1\nA1,Secret-2\nold, bad \nb ad,Secret-3\n中文,Secret-4\nc1,\" Secret-5\"\nc2,Se%(cret)s\nc3,Secret-6,g/x\nc4,Se,cret,n,extra\nc5,Secret-7,,{long_note}\nc6;Secret-8\n,Secret-9\nc7,\"Secret-10"
    );
    let p = bulk_users::preview(&env, &text).unwrap();
    let got: Vec<Status> = p.rows.iter().map(|r| r.status).collect();
    use Status::{Duplicate, Existing as Old, Invalid, New};
    assert_eq!(
        got,
        [New, Duplicate, Old, Invalid, Invalid, Invalid, Invalid, Invalid, Invalid, Invalid, Invalid, Invalid, Invalid]
    );
    assert_eq!(p.rows[2].name, "Old");
    assert_eq!((p.rows[3].name.as_str(), p.rows[4].name.as_str(), p.rows[10].name.as_str()), ("", "中文", ""));
    assert!(p.rows[5].reason.as_deref().unwrap().contains("开头和结尾不能有空格"));
    assert!(p.rows[6].reason.as_deref().unwrap().contains("%("));
    let shown = serde_json::to_string(&p).unwrap();
    assert!(!shown.contains("Secret") && !shown.contains("cret)") && !shown.contains("Old-pw"), "{shown}");

    let before = read(&env, &env.passwd_path());
    let e = bulk_users::apply(&env, &params(&text, &p)).map(|_| ()).unwrap_err();
    assert_eq!(e.kind, ErrorKind::InvalidValue);
    assert!(!e.message.contains("Secret"), "{}", e.message);
    assert_eq!(read(&env, &env.passwd_path()), before);
    let mut skip = params(&text, &p);
    skip.skip_invalid = true;
    let done = bulk_users::apply(&env, &skip).unwrap();
    assert_eq!((done.created.len(), done.skipped_invalid.len(), done.skipped_duplicate.as_slice()), (1, 10, &[2][..]));

    let e = bulk_users::preview(&env, &"u\n".repeat(bulk_users::MAX_ROWS + 1)).map(|_| ()).unwrap_err();
    assert!(e.message.contains("2000"), "{}", e.message);
    let e = bulk_users::preview(&env, &"u".repeat(bulk_users::MAX_BYTES + 1)).map(|_| ()).unwrap_err();
    assert!(e.message.contains("512 KB"), "{}", e.message);
}

#[test]
fn existing_accounts_are_skipped_or_only_get_groups_and_notes() {
    let (_dir, env) = fixture();
    users::add_user(&env, "Old", Some("Old-pw-1")).unwrap();
    users::add_user(&env, "off", Some("Off-pw-1")).unwrap();
    users::disable(&env, "off").unwrap();
    notes::set(&env, notes::Kind::User, "off", "原备注").unwrap();
    let passwd = read(&env, &env.passwd_path());
    let text = "old,New-pw,dev,张三\noff,New-pw,dev,新备注\n";

    let done = import(&env, text).unwrap();
    assert!(done.created.is_empty() && done.existing.iter().all(|t| t.action == "skipped"));
    assert_eq!(read(&env, &env.passwd_path()), passwd);
    assert!(!read(&env, &env.authz_path()).contains("dev"));

    let p = bulk_users::preview(&env, text).unwrap();
    assert!(p.new_groups.is_empty());
    assert_eq!(p.new_groups_for_existing, ["dev"]);
    assert!(p.rows[1].disabled && !p.rows[1].add_note);
    let mut add = params(text, &p);
    add.existing = Existing::Add;
    let done = bulk_users::apply(&env, &add).unwrap();
    assert_eq!(done.groups_created, ["dev"]);
    assert_eq!((done.existing[0].action, done.existing[0].added_note), ("updated", true));
    assert_eq!(read(&env, &env.passwd_path()), passwd);
    assert!(read(&env, &env.authz_path()).contains("dev = Old, off"));
    let n = notes::get(&env).unwrap().users;
    assert_eq!((n["Old"].as_str(), n["off"].as_str()), ("张三", "原备注"));
    let again = bulk_users::preview(&env, text).unwrap();
    let mut add = params(text, &again);
    add.existing = Existing::Add;
    assert!(bulk_users::apply(&env, &add).unwrap().existing.iter().all(|t| t.action == "unchanged"));
}

#[test]
fn files_changed_after_the_preview_are_refused() {
    let (_dir, env) = fixture();
    let p = bulk_users::preview(&env, "n1\n").unwrap();
    users::add_user(&env, "other", None).unwrap();
    let e = bulk_users::apply(&env, &params("n1\n", &p)).map(|_| ()).unwrap_err();
    assert_eq!(e.kind, ErrorKind::AuthzChanged);
    let p = bulk_users::preview(&env, "n1\n").unwrap();
    users::add_group(&env, "late").unwrap();
    let e = bulk_users::apply(&env, &params("n1\n", &p)).map(|_| ()).unwrap_err();
    assert_eq!(e.kind, ErrorKind::AuthzChanged);
}

#[test]
fn a_thousand_lines_preview_within_a_second() {
    let (_dir, env) = fixture();
    let existing: String = (0..1000).map(|i| format!("old{i} = pw{i}\n")).collect();
    std::fs::write(env.passwd_path(), format!("[users]\n{existing}")).unwrap();
    let text: String = (0..1000).map(|i| format!("new{i}\tPass-{i}\tg{} dev\t备注 {i}\n", i % 20)).collect();
    let started = std::time::Instant::now();
    let p = bulk_users::preview(&env, &text).unwrap();
    assert!(started.elapsed() < Duration::from_secs(1), "{:?}", started.elapsed());
    assert_eq!((p.counts.new, p.new_groups.len()), (1000, 21));
    let done = bulk_users::apply(&env, &params(&text, &p)).unwrap();
    assert_eq!(done.created.len(), 1000);
    assert_eq!(users::login_names(&env).unwrap().0.len(), 2000);
}

#[test]
fn imported_accounts_log_in_with_given_and_generated_passwords() {
    let (dir, env) = fixture();
    std::fs::write(env.repo_path("proj").join("conf/svnserve.conf"), repos::svnserve_conf_text()).unwrap();
    std::fs::write(env.authz_path(), "[groups]\nteam =\n\n[/]\n@team = rw\n").unwrap();
    let special = ["#lead-hash", "a=b=c", "[section]x", "in ner space", "semi;colon:#", "100%sure", "密码口令"];
    let mut text: String = special.iter().enumerate().map(|(i, pw)| format!("s{i}\t{pw}\tteam\n")).collect();
    text.push_str("gen\t\tteam\n");
    let done = import(&env, &text).unwrap();
    assert_eq!(done.created.len(), special.len() + 1);
    assert!(done.created.last().unwrap().generated);
    let manager = Manager::new();
    manager.start(&env).unwrap();
    for c in &done.created {
        let (ok, err) = login(&env, &dir.path().join("svn-config"), "proj", &c.name, &c.password);
        assert!(ok, "{}: {err}", c.name);
    }
    assert!(!login(&env, &dir.path().join("svn-config"), "proj", "s0", "wrong").0);
    manager.stop(&env).unwrap();
}

#[test]
fn sasl_repositories_are_listed() {
    let (_dir, env) = fixture();
    let conf = env.repo_path("proj").join("conf/svnserve.conf");
    std::fs::write(conf, format!("{}[sasl]\nuse-sasl = true\n", repos::svnserve_conf_text())).unwrap();
    assert_eq!(bulk_users::preview(&env, "n1").unwrap().sasl_repos, ["proj"]);
    assert_eq!(import(&env, "n1").unwrap().sasl_repos, ["proj"]);
}

// ------------------------------------------------------------------ failing writes

type Fails = Box<dyn FnMut(&Path) -> bool + Send>;

/// The local node, except that writing (or renaming onto) a chosen file fails.
struct Failing {
    inner: LocalNode,
    fails: Mutex<Fails>,
}

impl Failing {
    fn check(&self, path: &Path) -> NodeResult<()> {
        if (self.fails.lock().unwrap())(path) {
            return Err(CommandError::other("磁盘写入失败（测试）"));
        }
        Ok(())
    }
}

impl Node for Failing {
    fn id(&self) -> &str {
        "local"
    }
    fn platform(&self) -> &'static str {
        self.inner.platform()
    }
    fn exists(&self, p: &Path) -> bool {
        self.inner.exists(p)
    }
    fn is_dir(&self, p: &Path) -> bool {
        self.inner.is_dir(p)
    }
    fn read(&self, p: &Path) -> NodeResult<Vec<u8>> {
        self.inner.read(p)
    }
    fn write_atomic(&self, p: &Path, d: &[u8]) -> NodeResult<()> {
        self.check(p)?;
        self.inner.write_atomic(p, d)
    }
    fn list_dir(&self, p: &Path) -> NodeResult<Vec<DirEntry>> {
        self.inner.list_dir(p)
    }
    fn mkdir_all(&self, p: &Path) -> NodeResult<()> {
        self.inner.mkdir_all(p)
    }
    fn remove_file(&self, p: &Path) -> NodeResult<()> {
        self.inner.remove_file(p)
    }
    fn remove_dir_all(&self, p: &Path) -> NodeResult<()> {
        self.inner.remove_dir_all(p)
    }
    fn rename(&self, a: &Path, b: &Path) -> NodeResult<()> {
        self.check(b)?;
        self.inner.rename(a, b)
    }
    fn copy_file(&self, a: &Path, b: &Path) -> NodeResult<()> {
        self.inner.copy_file(a, b)
    }
    fn set_executable(&self, p: &Path) -> NodeResult<()> {
        self.inner.set_executable(p)
    }
    fn file_mode(&self, p: &Path) -> Option<u32> {
        self.inner.file_mode(p)
    }
    fn set_mode(&self, p: &Path, m: u32) -> NodeResult<()> {
        self.inner.set_mode(p, m)
    }
    fn set_private(&self, p: &Path) -> NodeResult<()> {
        self.inner.set_private(p)
    }
    fn dir_size(&self, p: &Path) -> u64 {
        self.inner.dir_size(p)
    }
    fn trash(&self, p: &Path) -> NodeResult<()> {
        self.inner.trash(p)
    }
    fn run(
        &self,
        program: &Path,
        args: &[String],
        stdin: Option<&[u8]>,
        timeout: Duration,
        on_line: &mut dyn FnMut(&str),
    ) -> NodeResult<RunOutput> {
        self.inner.run(program, args, stdin, timeout, on_line)
    }
    fn run_cancellable(
        &self,
        program: &Path,
        args: &[String],
        timeout: Duration,
        cancel: &AtomicBool,
        on_line: &mut dyn FnMut(&str),
    ) -> NodeResult<RunOutput> {
        self.inner.run_cancellable(program, args, timeout, cancel, on_line)
    }
    fn run_stream(
        &self,
        program: &Path,
        args: &[String],
        io: Streams,
        cancel: &AtomicBool,
        on_line: &mut dyn FnMut(&str),
        on_bytes: &mut dyn FnMut(u64),
    ) -> NodeResult<RunOutput> {
        self.inner.run_stream(program, args, io, cancel, on_line, on_bytes)
    }
}

/// Import while `fails` breaks writes; the error and the three files before and after.
fn failed_import(fails: impl FnOnce(PathBuf, PathBuf, PathBuf) -> Fails) -> (CommandError, [String; 3], [String; 3]) {
    let (_dir, mut env) = fixture();
    users::add_user(&env, "first", Some("First-pw-1")).unwrap();
    notes::set(&env, notes::Kind::User, "first", "原有").unwrap();
    let paths = [env.passwd_path(), env.authz_path(), env.conf_dir().join(notes::NOTES_FILE)];
    let before = paths.clone().map(|p| read(&env, &p));
    let text = "n1,Secret-pw-9,team,备注\n";
    let p = bulk_users::preview(&env, text).unwrap();
    let fails = fails(paths[0].clone(), paths[1].clone(), paths[2].clone());
    env.node = Arc::new(Failing { inner: LocalNode::new(), fails: Mutex::new(fails) });
    let e = bulk_users::apply(&env, &params(text, &p)).map(|_| ()).unwrap_err();
    assert!(!e.message.contains("Secret-pw"), "{}", e.message);
    let after = paths.map(|p| read(&env, &p));
    (e, before, after)
}

#[test]
fn a_failed_authz_or_notes_write_puts_every_file_back() {
    let (e, before, after) = failed_import(|_, authz, _| Box::new(move |p| p == authz));
    assert!(e.message.contains("已恢复到导入前的状态"), "{}", e.message);
    assert_eq!(before, after);
    let (e, before, after) = failed_import(|_, _, notes| Box::new(move |p| p == notes));
    assert!(e.message.contains("已恢复到导入前的状态"), "{}", e.message);
    assert_eq!(before, after);
}

#[test]
fn a_failed_rollback_is_reported_as_it_is() {
    let (e, before, after) = failed_import(|passwd, authz, _| {
        let mut writes = 0;
        Box::new(move |p| {
            writes += usize::from(p == passwd);
            p == authz || (p == passwd && writes > 1)
        })
    });
    assert!(e.message.contains("回滚也失败了") && e.message.contains("conf/passwd 没能恢复"), "{}", e.message);
    assert!(e.message.contains("passwd.bak-") || e.message.contains("备份"), "{}", e.message);
    assert!(after[0].contains("n1 = ") && before[1] == after[1]);
}

#[tokio::test]
async fn import_rpcs_take_camel_case_params() {
    let dir = tempfile::tempdir().unwrap();
    let (ctx, _rx) = crate::rpc::Ctx::for_test(dir.path().join("config"));
    let call = |method: &'static str, p| {
        let ctx = ctx.clone();
        async move { super::api::dispatch(&ctx, method, p).await.expect("a server method") }
    };
    let set = json!({ "node": "local", "patch": { "root": dir.path().join("repos"), "port": free_port(),
        "backup_dir": dir.path().join("backups"), "schedule": { "enabled": false, "time": "04:15", "keep": 3 } } });
    call("server_node_set", set).await.unwrap();
    call("repo_admin_create", json!({ "node": "local", "name": "demo" })).await.unwrap();
    let pv = call("users_import_preview", json!({ "node": "local", "text": "u1,,dev" })).await.unwrap();
    assert_eq!(pv["rows"][0]["status"], "new");
    let done = call(
        "users_import_apply",
        json!({ "node": "local", "text": "u1,,dev", "passwdSha256": pv["passwd_sha256"],
            "authzSha256": pv["authz_sha256"], "existing": "add", "skipInvalid": true }),
    )
    .await
    .unwrap();
    assert_eq!(done["created"][0]["password"].as_str().unwrap().len(), 16);
    assert_eq!(done["groups_created"], json!(["dev"]));
    assert!(authz::read_current(&env_in(dir.path(), 1)).unwrap().0.contains("dev = u1"));
}
