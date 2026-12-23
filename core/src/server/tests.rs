// End-to-end tests: real repositories in temp directories, a real svnserve on a free port,
// the real svn / svnmucc clients.

use std::path::Path;
use std::process::Command;

use serde_json::{json, Value};

use super::authz::{self, SaveOptions};
use super::backup;
use super::config;
use super::env::test_support::{env_in, free_port};
use super::env::Env;
use super::hooks::{self, HookConfig};
use super::repos;
use super::svnserve::{self, Manager, PortState};
use super::users;
use crate::rpc::Ctx;
use crate::svn::error::ErrorKind;

const ADMIN_PW: &str = "Adm1n-pass-77";
const DEV_PW: &str = "D3v-pass-4242";

fn tool(name: &str) -> String {
    super::tools::find(&super::node::LocalNode::new(), name, false)
        .unwrap_or_else(|| panic!("{name} is needed for these tests"))
        .path
}

/// Run an svn client tool; (success, stdout + stderr).
fn client(tool_name: &str, user: Option<(&str, &str)>, args: &[&str]) -> (bool, String) {
    let mut cmd = Command::new(tool(tool_name));
    cmd.env("LC_ALL", "en_US.UTF-8").arg("--non-interactive").arg("--no-auth-cache");
    if let Some((u, p)) = user {
        cmd.args(["--username", u, "--password", p]);
    }
    let out = cmd.args(args).output().unwrap();
    (out.status.success(), format!("{}{}", String::from_utf8_lossy(&out.stdout), String::from_utf8_lossy(&out.stderr)))
}

fn url(env: &Env, repo: &str) -> String {
    format!("svn://127.0.0.1:{}/{repo}", env.cfg.port)
}

struct Fixture {
    dir: tempfile::TempDir,
    env: Env,
    manager: Manager,
}

fn fixture() -> Fixture {
    let dir = tempfile::tempdir().unwrap();
    let env = env_in(dir.path(), free_port());
    Fixture { dir, env, manager: Manager::new() }
}

const TEAM_AUTHZ: &str = "[groups]\nadmins = root1\ndev = dev1\n\n[/]\n@admins = rw\n@dev = rw\n";

/// A repository `proj` with the standard layout, users root1 / dev1, svnserve running.
fn team(f: &Fixture) {
    repos::create(&f.env, "proj", true).unwrap();
    users::add_user(&f.env, "root1", Some(ADMIN_PW)).unwrap();
    users::add_user(&f.env, "dev1", Some(DEV_PW)).unwrap();
    authz::save_text(&f.env, TEAM_AUTHZ, SaveOptions { base_sha: None, check_lockout: true }).unwrap();
    f.manager.start(&f.env).unwrap();
    let admin = Some(("root1", ADMIN_PW));
    let u = url(&f.env, "proj");
    let (ok, text) = client(
        "svnmucc",
        admin,
        &["-m", "seed", "put", "/dev/null", &format!("{u}/trunk/a.txt"), "mkdir", &format!("{u}/trunk/src")],
    );
    assert!(ok, "{text}");
    let (ok, text) = client(
        "svnmucc",
        admin,
        &["-m", "branch", "cp", "HEAD", &format!("{u}/trunk"), &format!("{u}/branches/b1")],
    );
    assert!(ok, "{text}");
    let (ok, text) = client("svnmucc", admin, &["-m", "feature", "put", "/dev/null", &format!("{u}/branches/b1/feature.txt")]);
    assert!(ok, "{text}");
}

/// Check out trunk as `user`, merge branches/b1 into it, commit. (success, output)
fn merge_commit(f: &Fixture, user: (&str, &str), wc_name: &str) -> (bool, String) {
    let wc = f.dir.path().join(wc_name);
    let wc_s = wc.to_string_lossy().into_owned();
    let u = url(&f.env, "proj");
    let (ok, text) = client("svn", Some(user), &["checkout", &format!("{u}/trunk"), &wc_s]);
    assert!(ok, "{text}");
    let (ok, text) = client("svn", Some(user), &["merge", &format!("{u}/branches/b1"), &wc_s]);
    assert!(ok, "{text}");
    client("svn", Some(user), &["commit", "-m", "merge b1", &wc_s])
}

fn youngest(env: &Env, repo: &str) -> u64 {
    let out = env.run_tool_ok("svnlook", &["youngest", &env.repo_path(repo).to_string_lossy()]).unwrap();
    out.trim().parse().unwrap()
}

fn parsed(text: &str) -> authz::Parsed {
    let p = authz::parse(text);
    assert!(p.errors.is_empty(), "{:?}", p.errors);
    p
}

// ------------------------------------------------------------------ repositories and svnserve

#[test]
fn create_repo_start_svnserve_and_list_with_a_passwd_user() {
    let f = fixture();
    let made = repos::create(&f.env, "team-docs", true).unwrap();
    assert_eq!(made.youngest, Some(1));
    assert!(made.uuid.as_deref().map(|u| u.len() == 36).unwrap_or(false));
    assert!(made.last_date.as_deref().unwrap().ends_with('Z'));
    assert_eq!(made.last_message.as_deref(), Some(repos::layout_message().as_str()));
    assert!(made.size_bytes > 0);
    let conf = f.env.read_text(&f.env.repo_path("team-docs").join("conf/svnserve.conf")).unwrap();
    assert!(conf.contains("anon-access = none") && conf.contains("auth-access = write"));
    assert!(conf.contains("password-db = ../../conf/passwd") && conf.contains("authz-db = ../../conf/authz"));
    assert!(f.env.passwd_path().exists() && f.env.authz_path().exists());

    // Bad and duplicate names.
    assert_eq!(repos::create(&f.env, "team-docs", false).unwrap_err().kind, ErrorKind::DuplicateName);
    assert_eq!(repos::create(&f.env, "TEAM-DOCS", false).unwrap_err().kind, ErrorKind::DuplicateName);
    for bad in ["a b", ".x", "conf", "中文", "a/b", ""] {
        assert_eq!(repos::create(&f.env, bad, false).unwrap_err().kind, ErrorKind::InvalidName, "{bad}");
    }
    // A repository without layout starts at r0 with no author.
    let plain = repos::create(&f.env, "plain", false).unwrap();
    assert_eq!((plain.youngest, plain.last_author.clone(), plain.last_date.clone()), (Some(0), None, None));
    assert_eq!(repos::list(&f.env).unwrap().len(), 2);

    // A user who can read.
    users::add_user(&f.env, "alice", Some("alice-pw-1")).unwrap();
    users::add_group(&f.env, "staff").unwrap();
    users::set_members(&f.env, "staff", &["alice".to_string()]).unwrap();
    let text = "[groups]\nadmins =\nstaff = alice\n\n[/]\n@admins = rw\n@staff = rw\n";
    authz::save_text(&f.env, text, SaveOptions { base_sha: None, check_lockout: true }).unwrap();

    let before = f.manager.status(&f.env);
    assert_eq!(before.state, "stopped");
    let started = f.manager.start(&f.env).unwrap();
    assert_eq!(started.state, "running");
    assert!(started.pid.is_some() && started.started_at.is_some());
    assert_eq!(started.local_url, format!("svn://127.0.0.1:{}", f.env.cfg.port));
    // Starting again is harmless.
    assert_eq!(f.manager.start(&f.env).unwrap().pid, started.pid);

    let (ok, text) = client("svn", Some(("alice", "alice-pw-1")), &["ls", &url(&f.env, "team-docs")]);
    assert!(ok, "{text}");
    assert!(text.contains("trunk/") && text.contains("branches/") && text.contains("tags/"));
    let (ok, text) = client("svn", Some(("alice", "wrong")), &["ls", &url(&f.env, "team-docs")]);
    assert!(!ok && text.contains("E170001"), "{text}");
    let (ok, _) = client("svn", None, &["ls", &url(&f.env, "team-docs")]);
    assert!(!ok, "anonymous access is off");

    let stopped = f.manager.stop(&f.env).unwrap();
    assert_eq!(stopped.state, "stopped");
    let (ok, _) = client("svn", Some(("alice", "alice-pw-1")), &["ls", &url(&f.env, "team-docs")]);
    assert!(!ok);
}

#[test]
fn delete_asks_for_the_name_and_goes_to_the_trash() {
    let f = fixture();
    repos::create(&f.env, "old", false).unwrap();
    let e = repos::delete(&f.env, "old", "other", true).unwrap_err();
    assert_eq!(e.kind, ErrorKind::ConfirmMismatch);
    assert!(f.env.repo_path("old").exists());
    repos::delete(&f.env, "old", "old", true).unwrap();
    assert!(!f.env.repo_path("old").exists());
    assert!(f.dir.path().join("trash").read_dir().unwrap().count() == 1, "moved, not deleted");
    assert_eq!(repos::delete(&f.env, "old", "old", true).unwrap_err().kind, ErrorKind::NotFound);
}

#[test]
fn port_taken_by_others_or_by_another_svnserve() {
    let f = fixture();
    repos::create(&f.env, "r", false).unwrap();
    // Something that is not svnserve.
    let listener = std::net::TcpListener::bind(("0.0.0.0", f.env.cfg.port)).unwrap();
    assert_eq!(svnserve::probe_port(f.env.cfg.port), PortState::Other);
    assert_eq!(f.manager.status(&f.env).state, "port_in_use");
    let e = f.manager.start(&f.env).unwrap_err();
    assert_eq!(e.kind, ErrorKind::PortInUse);
    drop(listener);

    // An svnserve OpenSvn did not start.
    let mut external = Command::new(tool("svnserve"))
        .args(["-d", "--foreground", "-r"])
        .arg(f.env.root())
        .args(["--listen-port", &f.env.cfg.port.to_string(), "--listen-host", "127.0.0.1"])
        .spawn()
        .unwrap();
    for _ in 0..50 {
        if svnserve::probe_port(f.env.cfg.port) == PortState::Svnserve {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(100));
    }
    assert_eq!(svnserve::probe_port(f.env.cfg.port), PortState::Svnserve);
    assert_eq!(f.manager.status(&f.env).state, "external");
    assert_eq!(f.manager.start(&f.env).unwrap_err().kind, ErrorKind::ExternalSvnserve);
    assert_eq!(f.manager.stop(&f.env).unwrap_err().kind, ErrorKind::ExternalSvnserve);

    // Restoring a backup while it runs is refused.
    let noop = |_p: backup::Progress| {};
    let b = backup::create(&f.env, "r", "manual", &noop).unwrap();
    let e = backup::restore(&f.env, &f.manager, "r", &b.id, "r", &noop).unwrap_err();
    assert_eq!(e.kind, ErrorKind::ServerBusy);
    let _ = external.kill();
    let _ = external.wait();
}

#[test]
fn shared_files_are_reported_per_repository() {
    let f = fixture();
    repos::create(&f.env, "a", false).unwrap();
    repos::create(&f.env, "b", false).unwrap();
    let mut both = repos::shared_users(&f.env, "password-db", &f.env.passwd_path());
    both.sort();
    assert_eq!(both, vec!["a", "b"]);
    // b gets its own authz file.
    let conf = f.env.repo_path("b").join("conf/svnserve.conf");
    let text = f.env.read_text(&conf).unwrap().replace("../../conf/authz", "authz");
    std::fs::write(&conf, text).unwrap();
    assert_eq!(repos::shared_users(&f.env, "authz-db", &f.env.authz_path()), vec!["a"]);
    let overview = users::overview(&f.env).unwrap();
    assert_eq!(overview.authz.used_by, vec!["a"]);
    assert!(overview.plain_text_passwords);
    assert_eq!(repos::info(&f.env, "a").unwrap().auth_access.as_deref(), Some("write"));
}

// ------------------------------------------------------------------ users

#[test]
fn passwords_are_shown_once_and_never_listed() {
    let f = fixture();
    let created = users::add_user(&f.env, "lin.zy", None).unwrap();
    assert_eq!(created.password.len(), 16);
    let secret = created.password.clone();
    let typed = users::add_user(&f.env, "xu.jn", Some("My-typed-pw-9")).unwrap();
    assert_eq!(typed.password, "My-typed-pw-9");
    // The file holds them in plain text.
    let file = f.env.read_text(&f.env.passwd_path()).unwrap();
    assert!(file.contains(&secret));

    let listing = serde_json::to_string(&users::overview(&f.env).unwrap()).unwrap();
    assert!(listing.contains("lin.zy") && !listing.contains(&secret) && !listing.contains("My-typed-pw-9"));
    // Errors never carry a password either.
    let dup = users::add_user(&f.env, "LIN.ZY", Some("Another-pw-5")).unwrap_err();
    assert_eq!(dup.kind, ErrorKind::DuplicateName);
    let bad = users::add_user(&f.env, "bad name", Some("Another-pw-5")).unwrap_err();
    let weak = users::add_user(&f.env, "ok.name", Some(" lead")).unwrap_err();
    for e in [&dup, &bad, &weak] {
        let text = serde_json::to_string(e).unwrap();
        assert!(!text.contains("Another-pw-5") && !text.contains(&secret) && !text.contains("lead"), "{text}");
    }
    // The saved authz and its backups do not contain passwords.
    let snap = serde_json::to_string(&authz::get(&f.env).unwrap()).unwrap();
    assert!(!snap.contains(&secret));

    let reset = users::reset_password(&f.env, "lin.zy", None).unwrap();
    assert_ne!(reset.password, secret);
    assert!(!f.env.read_text(&f.env.passwd_path()).unwrap().contains(&secret));
    assert_eq!(users::reset_password(&f.env, "nobody", None).unwrap_err().kind, ErrorKind::NotFound);
    // Each change left a backup of the file before it.
    let backups = std::fs::read_dir(f.env.conf_dir())
        .unwrap()
        .flatten()
        .filter(|e| e.file_name().to_string_lossy().starts_with("passwd.bak-"))
        .count();
    assert!(backups >= 2);
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = std::fs::metadata(f.env.passwd_path()).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode, 0o600, "passwd is private");
    }
}

#[test]
fn groups_and_membership() {
    let f = fixture();
    repos::ensure_node_conf(&f.env).unwrap();
    users::add_user(&f.env, "zhou.mh", Some("pw-zhou-1")).unwrap();
    users::add_user(&f.env, "lin.zy", Some("pw-lin-1")).unwrap();
    users::set_members(&f.env, "admins", &["zhou.mh".into()]).unwrap();
    users::add_group(&f.env, "dev").unwrap();
    assert_eq!(users::add_group(&f.env, "dev").unwrap_err().kind, ErrorKind::DuplicateName);
    assert_eq!(users::add_group(&f.env, "bad name").unwrap_err().kind, ErrorKind::InvalidName);
    users::set_members(&f.env, "dev", &["lin.zy".into(), "zhou.mh".into()]).unwrap();
    assert_eq!(users::set_members(&f.env, "dev", &["ghost".into()]).unwrap_err().kind, ErrorKind::NotFound);
    assert_eq!(users::set_members(&f.env, "nogroup", &[]).unwrap_err().kind, ErrorKind::NotFound);
    let overview = users::overview(&f.env).unwrap();
    let zhou = overview.users.iter().find(|u| u.name == "zhou.mh").unwrap();
    assert_eq!(zhou.groups, vec!["admins", "dev"]);

    // A group that rules mention cannot be deleted.
    let text = format!("{}\n[/trunk]\n@dev = rw\n", f.env.read_text(&f.env.authz_path()).unwrap());
    authz::save_text(&f.env, &text, SaveOptions { base_sha: None, check_lockout: true }).unwrap();
    let e = users::remove_group(&f.env, "dev").unwrap_err();
    assert_eq!(e.kind, ErrorKind::InUse);
    assert!(e.message.contains("/trunk"));
    users::remove_group(&f.env, "admins").unwrap_err();
    // Removing a user takes them out of the groups.
    users::remove_user(&f.env, "lin.zy").unwrap();
    let after = users::overview(&f.env).unwrap();
    assert!(after.users.iter().all(|u| u.name != "lin.zy"));
    assert_eq!(after.groups.iter().find(|g| g.name == "dev").unwrap().members, vec!["zhou.mh"]);
}

// ------------------------------------------------------------------ authz

#[test]
fn parse_and_effective_permissions() {
    let text = "\
[groups]
admins = zhou.mh, gao.yuan
dev = lin.zy, chen.sq, @admins
ci = ci-build

[/]
@admins = rw
@dev = r
@ci = r
* =

[/trunk]
@dev = rw

[/trunk/secret]
@dev =
lin.zy = r

[proj:/trunk]
chen.sq = r

[/tags]
@ci = rw
$authenticated = r
";
    let p = parsed(text);
    assert_eq!(p.groups.len(), 3);
    assert_eq!(p.sections.len(), 5);
    let acc = |user: Option<&str>, repo: &str, path: &str| authz::effective(&p, user, repo, path).access;
    // The closest section with a matching rule decides.
    assert_eq!(acc(Some("zhou.mh"), "other", "/"), "rw");
    assert_eq!(acc(Some("lin.zy"), "other", "/"), "r");
    assert_eq!(acc(Some("lin.zy"), "other", "/trunk"), "rw");
    assert_eq!(acc(Some("lin.zy"), "other", "/trunk/src/a.c"), "rw", "inherits from /trunk");
    // Nested groups: dev contains @admins, so admins also get dev's rw on /trunk (union with their rw at /).
    assert_eq!(acc(Some("gao.yuan"), "other", "/trunk"), "rw");
    // Same section: the user entry and the group entry add up (union).
    assert_eq!(acc(Some("lin.zy"), "other", "/trunk/secret"), "r");
    assert_eq!(acc(Some("chen.sq"), "other", "/trunk/secret/x"), "", "@dev = (no access) and no entry of his own");
    // A user no rule at /trunk names falls back to the parent.
    assert_eq!(acc(Some("ci-build"), "other", "/trunk"), "r");
    // `*` with no access, and an unknown user.
    assert_eq!(acc(Some("nobody"), "other", "/"), "");
    assert_eq!(acc(None, "other", "/"), "");
    // repo-specific sections win at the same path; only for that repo.
    assert_eq!(acc(Some("chen.sq"), "proj", "/trunk"), "r");
    assert_eq!(acc(Some("chen.sq"), "other", "/trunk"), "rw");
    // $authenticated and the union with @ci = rw.
    assert_eq!(acc(Some("ci-build"), "other", "/tags"), "rw");
    assert_eq!(acc(Some("nobody"), "other", "/tags/v1"), "r");
    assert_eq!(acc(None, "other", "/tags"), "");
    let why = authz::effective(&p, Some("lin.zy"), "other", "/trunk/secret");
    assert_eq!(why.section.as_deref(), Some("/trunk/secret"));
    assert_eq!(why.matched.len(), 2);
    // `~` negation.
    let p2 = parsed("[groups]\ng = a\n\n[/]\n~@g = r\n");
    assert_eq!(authz::effective(&p2, Some("b"), "", "/x").access, "r");
    assert_eq!(authz::effective(&p2, Some("a"), "", "/x").access, "");
}

#[test]
fn parse_reports_errors_with_line_numbers() {
    let p = authz::parse("[groups]\ndev = a\n\n[/]\n@ghost = rw\nbob = write\nnoequals\n[bad\n");
    let msgs: Vec<String> = p.errors.iter().map(|e| format!("{}:{}", e.line, e.message)).collect();
    assert!(msgs.iter().any(|m| m.contains("@ghost")), "{msgs:?}");
    assert!(p.errors.iter().any(|e| e.line == 6), "bad access value");
    assert!(p.errors.iter().any(|e| e.line == 7), "missing =");
    assert!(p.errors.iter().any(|e| e.line == 8), "unclosed header");
    assert!(parsed("# only a comment\n").sections.is_empty());
    // Long member lists continue on indented lines.
    let p = parsed("[groups]\ng = a,\n  b,\n  c\n\n[/]\n@g = r\n");
    assert_eq!(p.groups[0].members, vec!["a", "b", "c"]);
}

#[test]
fn text_edits_keep_comments_and_other_sections() {
    let base = "# top\n[groups]\nadmins = a\n# keep me\ndev = b\n\n[/]\n@admins = rw\n\n[/trunk]\n@dev = r\n\n[/tags]\n@dev = rw\n";
    let replaced = authz::set_section(base, &None, "/trunk", Some(&[authz::Rule { principal: "@dev".into(), access: "rw".into() }]));
    assert!(replaced.contains("[/trunk]\n@dev = rw\n\n[/tags]"));
    assert!(replaced.contains("# keep me") && replaced.starts_with("# top"));
    let added = authz::set_section(base, &Some("repo".into()), "/x", Some(&[authz::Rule { principal: "*".into(), access: "r".into() }]));
    assert!(added.ends_with("\n\n[repo:/x]\n* = r\n"));
    let removed = authz::set_section(base, &None, "/trunk", None);
    assert!(!removed.contains("/trunk") && removed.contains("[/tags]"));
    parsed(&removed);
    let removed_last = authz::set_section(base, &None, "/tags", None);
    assert!(removed_last.ends_with("@dev = r\n"));
    let g = authz::set_group(base, "dev", Some(&["b".into(), "c".into()]));
    assert!(g.contains("dev = b, c\n") && g.contains("# keep me"));
    let g2 = authz::set_group(base, "ops", Some(&[]));
    assert!(g2.contains("dev = b\nops = \n\n[/]"), "{g2}");
    assert!(!authz::set_group(base, "dev", None).contains("dev = b"));
    assert!(authz::set_group("[/]\n* = r\n", "g", Some(&["a".into()])).starts_with("[groups]\ng = a\n\n[/]"));
    let edits: Vec<authz::RuleEdit> = serde_json::from_value(json!([
        { "path": "/trunk", "rules": [{ "principal": "@dev", "access": "" }] },
        { "path": "/tags", "rules": null }
    ]))
    .unwrap();
    let out = authz::apply_edits(base, &edits).unwrap();
    assert!(out.contains("[/trunk]\n@dev = \n") && !out.contains("/tags"));
}

#[test]
fn locked_out_detection() {
    let users = vec!["zhou.mh".to_string()];
    let nobody = |t: &str| authz::nobody_writes(&parsed(t), &users);
    assert!(nobody("[groups]\nadmins =\n\n[/]\n@admins = rw\n"), "an empty group helps nobody");
    assert!(nobody("[groups]\nadmins = zhou.mh\n\n[/]\n@admins = r\n* = r\n"), "everybody read-only");
    assert!(nobody("[/]\n* =\n"));
    assert!(!nobody("[groups]\nadmins = zhou.mh\n\n[/]\n@admins = rw\n"));
    assert!(!nobody("[/]\n* = rw\n"));
    assert!(!nobody("[/]\n$authenticated = rw\n"));
    assert!(!nobody("[/]\n* = r\n\n[/trunk]\nzhou.mh = rw\n"), "write on one path is enough");
    assert!(!nobody("[groups]\na = x\ng = @a\n\n[/]\n@g = rw\n"), "nested group with a member");
}

#[test]
fn lock_out_looks_at_every_repository_root_and_at_new_ones() {
    let users = vec!["zhou.mh".to_string()];
    let repos = vec!["a".to_string(), "b".to_string()];
    let locked = |t: &str| authz::locked_repos(&parsed(t), &users, &repos);
    assert!(locked("[/]\nzhou.mh = rw\n").is_empty());
    // Only one repository has a section: the other one and new ones have no writer.
    assert_eq!(locked("[a:/]\nzhou.mh = rw\n"), vec!["b", ""]);
    // A repository section takes the writer away from that repository only.
    assert_eq!(locked("[/]\nzhou.mh = rw\n\n[b:/]\nzhou.mh = r\n"), vec!["b"]);
    assert_eq!(locked("[/]\n* = r\n\n[/trunk]\nzhou.mh = rw\n"), vec!["a", "b", ""]);
    assert!(authz::locked_out(&parsed("[a:/]\nzhou.mh = rw\n"), &users, &repos));

    let more = |old: &str, new: &str| authz::locks_more(&parsed(old), &parsed(new), &users, &repos);
    let open = "[/]\nzhou.mh = rw\n";
    assert!(more(open, "[a:/]\nzhou.mh = rw\n"), "new repositories lose their writer");
    assert!(more(open, "[/]\nzhou.mh = rw\n\n[b:/]\nzhou.mh =\n"));
    // A repository that was read-only on purpose does not block later changes.
    let archived = "[/]\nzhou.mh = rw\n\n[b:/]\nzhou.mh = r\n";
    assert!(!more(archived, &format!("{archived}\n[a:/trunk]\n* = r\n")));
    assert!(more(open, "[/]\n* = r\n"), "nobody can write anywhere");
}

const SCOPED_AUTHZ: &str = "[groups]\ndev = d1, d2\nops = o1, d2\n\n[/]\n@dev = r\n@ops = r\n\n[/trunk]\n# shared\n@dev = rw\n\n[proj:/trunk]\n@ops = rw\n\n[/tags]\n@dev = rw\n* = r\n\n[proj:/tags]\n* = r\n";

#[test]
fn a_global_section_moves_to_one_repository() {
    // No repository section yet: the header is renamed, comments stay.
    let plain = "[groups]\ndev = d1\n\n[/]\n* = r\n\n[/trunk]\n# shared\n@dev = rw\n";
    let moved = authz::move_to_repo(plain, "proj", "/trunk").unwrap();
    assert_eq!(moved.text, plain.replace("[/trunk]", "[proj:/trunk]"));
    assert!(moved.changed.is_empty());

    // Merged: the repository's own rules win, the others are kept.
    let moved = authz::move_to_repo(SCOPED_AUTHZ, "proj", "/trunk").unwrap();
    let p = parsed(&moved.text);
    assert!(!p.sections.iter().any(|s| s.repo.is_none() && s.path == "/trunk"));
    let own = p.sections.iter().find(|s| s.repo.as_deref() == Some("proj") && s.path == "/trunk").unwrap();
    let rules: Vec<(&str, &str)> = own.rules.iter().map(|r| (r.principal.as_str(), r.access.as_str())).collect();
    assert_eq!(rules, vec![("@ops", "rw"), ("@dev", "rw")]);
    // d1 and d2 keep what they had; nobody changed.
    assert_eq!(moved.changed, vec![]);
    assert_eq!(authz::effective(&p, Some("d1"), "proj", "/trunk").access, "rw");
    assert_eq!(authz::effective(&p, Some("d1"), "other", "/trunk").access, "r", "other repositories lose the rule");

    // `*` in the repository section already hid the global rules: they are not revived.
    let moved = authz::move_to_repo(SCOPED_AUTHZ, "proj", "/tags").unwrap();
    assert!(moved.changed.is_empty(), "{:?}", moved.changed);
    assert_eq!(authz::effective(&parsed(&moved.text), Some("d1"), "proj", "/tags").access, "r");

    // A widening merge is reported.
    let two = "[groups]\nops = o1\n\n[/x]\no1 = rw\n\n[proj:/x]\n@ops = r\n";
    let moved = authz::move_to_repo(two, "proj", "/x").unwrap();
    assert_eq!(moved.changed, vec![authz::AccessChange { user: "o1".into(), before: "r".into(), after: "rw".into() }]);

    assert!(authz::move_to_repo(SCOPED_AUTHZ, "proj", "/nothing").is_err());
}

#[test]
fn removing_an_account_takes_its_own_rules_only() {
    let text = "[/]\n# c\nbob = rw\n~bob = r\n\n[proj:/x]\nbob = r\n\n[/y]\nbobby = r\nbob =\n";
    assert_eq!(authz::remove_principal(text, "bob"), "[/]\n# c\n~bob = r\n\n[/y]\nbobby = r\n");

    let f = fixture();
    repos::ensure_node_conf(&f.env).unwrap();
    users::add_user(&f.env, "bob", Some("pw-bob-1")).unwrap();
    users::add_user(&f.env, "root1", Some(ADMIN_PW)).unwrap();
    let base = "[groups]\nadmins = root1, bob\n\n[/]\n@admins = rw\nbob = rw\n\n[proj:/trunk]\nbob = r\n";
    authz::save_text(&f.env, base, SaveOptions { base_sha: None, check_lockout: true }).unwrap();
    let before = authz::backups(&f.env).unwrap().len();
    users::remove_user(&f.env, "bob").unwrap();
    let after = authz::read_current(&f.env).unwrap().0;
    assert_eq!(after, "[groups]\nadmins = root1\n\n[/]\n@admins = rw\n");
    assert_eq!(authz::backups(&f.env).unwrap().len(), before + 1, "one backup for groups and rules");
}

/// `effective` follows svn's own order: the deepest path first; at one path `[repo:/path]`
/// before `[/path]`. Compared with `svnauthz accessof` when it is installed.
#[test]
fn effective_agrees_with_svnauthz_on_repository_and_global_sections() {
    let text = "[groups]\ndev = d1, d2\n\n[/trunk]\n@dev = rw\nd2 = rw\n\n[proj:/trunk]\n@dev = r\n\n[proj:/]\nd1 = rw\nx = r\n\n[/]\n* = r\nd1 =\n\n[/trunk/a]\nx = rw\n";
    let p = parsed(text);
    let cases = [
        ("d1", "proj", "/trunk", "r"),
        ("d1", "other", "/trunk", "rw"),
        ("d1", "proj", "/", "rw"),
        ("d1", "other", "/", "r"),
        ("x", "proj", "/trunk", "r"),
        ("x", "proj", "/trunk/a/b", "rw"),
        ("d2", "proj", "/trunk/a", "r"),
    ];
    let tool = super::tools::find(&super::node::LocalNode::new(), "svnauthz", false).map(|t| t.path).or_else(|| {
        ["/opt/homebrew/opt/subversion/libexec/svn-tools/svnauthz", "/usr/lib/subversion/svnauthz"]
            .into_iter()
            .find(|p| Path::new(p).exists())
            .map(str::to_string)
    });
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("authz");
    std::fs::write(&file, text).unwrap();
    for (user, repo, path, want) in cases {
        assert_eq!(authz::effective(&p, Some(user), repo, path).access, want, "{user} {repo} {path}");
        if let Some(tool) = &tool {
            let out = Command::new(tool)
                .args(["accessof", "--username", user, "--repository", repo, "--path", path])
                .arg(&file)
                .output()
                .unwrap();
            let said = String::from_utf8_lossy(&out.stdout).trim().to_string();
            assert_eq!(if said == "no" { "" } else { said.as_str() }, want, "svnauthz {user} {repo} {path}: {said}");
        }
    }
}

// ------------------------------------------------------------------ login needed or not allowed

/// `svn` with its own configuration directory: no keychain, no access to the user's saved logins.
fn isolated(config: &Path, user: Option<(&str, &str)>, args: &[&str]) -> (bool, String) {
    let mut cmd = Command::new(tool("svn"));
    cmd.env("LC_ALL", if cfg!(target_os = "macos") { "en_US.UTF-8" } else { "C.UTF-8" })
        .arg("--non-interactive")
        .arg("--config-dir")
        .arg(config)
        .args(["--config-option", "config:auth:password-stores="])
        .args(["--config-option", "servers:global:store-passwords=yes"]);
    if let Some((u, p)) = user {
        cmd.args(["--username", u, "--password", p]);
    }
    let out = cmd.args(args).output().unwrap();
    (out.status.success(), String::from_utf8_lossy(&out.stderr).into_owned())
}

fn kind_of(stderr: &str) -> ErrorKind {
    crate::svn::error::CommandError::from(crate::svn::executor::SvnError::CommandFailed(stderr.into())).kind
}

/// Put `password` into the cache entry svn made (builds without plain-text storage keep only the name).
fn cache_password(config: &Path, password: &str) -> bool {
    let Ok(entries) = std::fs::read_dir(config.join("auth").join("svn.simple")) else { return false };
    let mut done = false;
    for file in entries.flatten().map(|e| e.path()) {
        let text = std::fs::read_to_string(&file).unwrap();
        if !text.contains("K 8\npassword\n") {
            let entry = format!("K 8\npasstype\nV 6\nsimple\nK 8\npassword\nV {}\n{password}\n", password.len());
            std::fs::write(&file, entry + &text).unwrap();
        }
        done = true;
    }
    done
}

#[tokio::test]
async fn refused_reads_ask_for_a_login_only_when_one_could_help() {
    if super::tools::find(&super::node::LocalNode::new(), "svnserve", false).is_none() {
        return;
    }
    let f = fixture();
    repos::create(&f.env, "proj", true).unwrap();
    for (u, p) in [("alice", "pw-alice"), ("bob", "pw-bob")] {
        users::add_user(&f.env, u, Some(p)).unwrap();
    }
    // bob may read everything but /branches.
    let rules = "[/]\nalice = rw\nbob = rw\n\n[/branches]\nbob =\n";
    authz::save_text(&f.env, rules, SaveOptions { base_sha: None, check_lockout: true }).unwrap();
    f.manager.start(&f.env).unwrap();
    let closed = format!("{}/branches", url(&f.env, "proj"));
    let open = format!("{}/trunk", url(&f.env, "proj"));
    let conf = f.env.repo_path("proj").join("conf").join("svnserve.conf");
    let passwd = f.env.passwd_path().to_string_lossy().into_owned();
    let authz_file = f.env.authz_path().to_string_lossy().into_owned();
    for anon in ["none", "read"] {
        std::fs::write(
            &conf,
            format!("[general]\nanon-access = {anon}\nauth-access = write\npassword-db = {passwd}\nauthz-db = {authz_file}\nrealm = opensvn-test-{}-{anon}\n", f.env.cfg.port),
        )
        .unwrap();
        for command in ["info", "list"] {
            let fresh = tempfile::tempdir().unwrap();
            // Nothing to log in with, a wrong password, an unknown account: ask for a login.
            for user in [None, Some(("alice", "wrong")), Some(("ghost", "pw"))] {
                let (ok, err) = isolated(fresh.path(), user, &[command, "--no-auth-cache", &closed]);
                assert!(!ok);
                assert_eq!(kind_of(&err), ErrorKind::AuthRequired, "anon={anon} {command} {user:?}: {err}");
            }
            // The right password, no read access; then the same from the saved login.
            let cache = tempfile::tempdir().unwrap();
            let bob = Some(("bob", "pw-bob"));
            let (ok, err) = isolated(cache.path(), bob, &["mkdir", "-m", "m", &format!("{open}/{anon}-{command}")]);
            assert!(ok, "{err}");
            let mut attempts = vec![isolated(cache.path(), bob, &[command, "--no-auth-cache", &closed])];
            if cache_password(cache.path(), "pw-bob") {
                attempts.push(isolated(cache.path(), None, &[command, &closed]));
            }
            for (ok, err) in attempts {
                assert!(!ok);
                // Another svn may word this differently; then it stays "log in".
                if err.contains("svn: E170001: Authorization failed") {
                    assert_eq!(kind_of(&err), ErrorKind::AuthzDenied, "anon={anon} {command}: {err}");
                } else if !err.contains("E210004") {
                    assert_eq!(kind_of(&err), ErrorKind::AuthRequired, "anon={anon} {command}: {err}");
                }
            }
        }
        // The repository browser's listing: also when `list` only says "Malformed network data".
        let own = tempfile::tempdir().unwrap();
        let mut session = crate::svn::net::NetSession::from_credentials(Some(&crate::svn::net::Credentials {
            username: "bob".into(),
            password: "pw-bob".into(),
            remember: false,
        }));
        session.args.push("--config-dir".into());
        session.args.push(own.path().to_string_lossy().into_owned());
        let failed = crate::repo::browse::list(&session, &closed, None).await.unwrap_err();
        let error = crate::svn::error::CommandError::from(failed);
        if cfg!(target_os = "macos") {
            assert_eq!(error.kind, ErrorKind::AuthzDenied, "anon={anon}: {}", error.message);
        }
    }
}

#[test]
fn save_flow_checks_backs_up_and_rolls_back() {
    let f = fixture();
    repos::ensure_node_conf(&f.env).unwrap();
    users::add_user(&f.env, "zhou.mh", Some("pw-zhou-1")).unwrap();
    fn opts(sha: Option<&str>) -> SaveOptions<'_> {
        SaveOptions { base_sha: sha, check_lockout: true }
    }
    let good = "[groups]\nadmins = zhou.mh\n\n[/]\n@admins = rw\n";
    let snap0 = authz::get(&f.env).unwrap();
    let saved = authz::save_text(&f.env, good, opts(Some(&snap0.sha256))).unwrap();
    assert!(saved.backup.as_deref().unwrap().starts_with("authz.bak-"));
    assert_eq!(f.env.read_text(&f.env.authz_path()).unwrap(), good);
    assert_eq!(saved.sha256, authz::sha_of(good));

    // The review: a diff and the three checks, without writing.
    let better = "[groups]\nadmins = zhou.mh\n\n[/]\n@admins = rw\n\n[/trunk]\nzhou.mh = rw\n";
    let pv = authz::preview(&f.env, better, Some(&saved.sha256)).unwrap();
    assert!(pv.changed && pv.valid && !pv.locked_out && !pv.changed_since_read);
    assert!(pv.diff.contains("+[/trunk]") && pv.diff.contains("+zhou.mh = rw"), "{}", pv.diff);
    assert_eq!(f.env.read_text(&f.env.authz_path()).unwrap(), good, "preview does not write");

    // Syntax errors.
    let e = authz::save_text(&f.env, "[/]\n@ghost = rw\n", opts(None)).unwrap_err();
    assert_eq!(e.kind, ErrorKind::AuthzInvalid);
    assert!(e.message.contains("@ghost"));
    // Locked out.
    let e = authz::save_text(&f.env, "[groups]\nadmins = zhou.mh\n\n[/]\n@admins = r\n", opts(None)).unwrap_err();
    assert_eq!(e.kind, ErrorKind::AuthzLockedOut);
    let pv = authz::preview(&f.env, "[/]\n* = r\n", None).unwrap();
    assert!(pv.locked_out);
    // Somebody else changed the file after it was read.
    std::fs::write(f.env.authz_path(), format!("{good}# edited elsewhere\n")).unwrap();
    let e = authz::save_text(&f.env, better, opts(Some(&saved.sha256))).unwrap_err();
    assert_eq!(e.kind, ErrorKind::AuthzChanged);
    assert!(authz::preview(&f.env, better, Some(&saved.sha256)).unwrap().changed_since_read);
    assert!(f.env.read_text(&f.env.authz_path()).unwrap().contains("edited elsewhere"), "the file was left alone");

    // Rollback to the first saved state: the file before it is backed up as well.
    let before_rollback = f.env.read_text(&f.env.authz_path()).unwrap();
    let list = authz::backups(&f.env).unwrap();
    assert!(!list.is_empty());
    let oldest_with_groups = list
        .iter()
        .find(|b| authz::backup_text(&f.env, &b.id).unwrap().contains("admins =\n"))
        .expect("the default file was backed up");
    authz::rollback(&f.env, &oldest_with_groups.id, None).unwrap_err(); // that file is locked out
    let first_good = list.iter().find(|b| authz::backup_text(&f.env, &b.id).unwrap() == good);
    assert!(first_good.is_none(), "good was never backed up, it was the current file when edited");
    authz::save_text(&f.env, better, opts(None)).unwrap();
    let list = authz::backups(&f.env).unwrap();
    let target = list.iter().find(|b| authz::backup_text(&f.env, &b.id).unwrap() == before_rollback).unwrap();
    let rolled = authz::rollback(&f.env, &target.id, None).unwrap();
    assert_eq!(f.env.read_text(&f.env.authz_path()).unwrap(), before_rollback);
    let backed = authz::backup_text(&f.env, rolled.backup.as_deref().unwrap()).unwrap();
    assert_eq!(backed, better, "the file before the rollback was backed up too");
    assert_eq!(authz::rollback(&f.env, "../../etc/passwd", None).unwrap_err().kind, ErrorKind::NotFound);
    assert!(authz::backups(&f.env).unwrap()[0].time.is_some());
}

#[test]
fn only_twenty_backups_are_kept() {
    let f = fixture();
    repos::ensure_node_conf(&f.env).unwrap();
    users::add_user(&f.env, "a", Some("pw-a-1")).unwrap();
    for i in 0..25 {
        let text = format!("[groups]\nadmins = a\n\n[/]\n@admins = rw\n# {i}\n");
        authz::save_text(&f.env, &text, SaveOptions { base_sha: None, check_lockout: true }).unwrap();
    }
    assert_eq!(authz::backups(&f.env).unwrap().len(), authz::BACKUPS_KEPT);
}

#[test]
fn protect_preset_text() {
    let base = TEAM_AUTHZ;
    let params = authz::ProtectParams {
        repo: None,
        target: "/trunk".into(),
        admin_group: "admins".into(),
        writable: vec!["src".into(), "/trunk/docs".into()],
        restricted_groups: vec!["dev".into()],
    };
    let text = authz::protect_text(base, &params).unwrap();
    let p = parsed(&text);
    let eff = |u: &str, path: &str| authz::effective(&p, Some(u), "proj", path).access;
    assert_eq!(eff("root1", "/trunk"), "rw");
    assert_eq!(eff("dev1", "/trunk"), "r");
    assert_eq!(eff("dev1", "/trunk/README.md"), "r");
    assert_eq!(eff("dev1", "/trunk/src/a.c"), "rw");
    assert_eq!(eff("dev1", "/trunk/docs"), "rw");
    assert_eq!(eff("stranger", "/trunk"), "r");
    assert_eq!(eff("dev1", "/branches/x"), "rw", "other paths are untouched");
    assert!(authz::preview(&Fixture_env(), &text, None).is_ok());
    // Applying it twice changes nothing more.
    assert_eq!(authz::protect_text(&text, &params).unwrap(), text);
    // Bad input.
    let mut bad = params.clone();
    bad.admin_group = "ghost".into();
    assert_eq!(authz::protect_text(base, &bad).unwrap_err().kind, ErrorKind::NotFound);
    let mut bad = params.clone();
    bad.target = "trunk".into();
    assert_eq!(authz::protect_text(base, &bad).unwrap_err().kind, ErrorKind::InvalidName);
    let mut bad = params.clone();
    bad.target = "/".into();
    assert!(authz::protect_text(base, &bad).is_err());
    let mut bad = params;
    bad.writable = vec!["../etc".into()];
    assert!(authz::protect_text(base, &bad).is_err());
    assert_eq!(authz::protect_side_effects().len(), 3);
}

#[allow(non_snake_case)]
fn Fixture_env() -> Env {
    let dir = tempfile::tempdir().unwrap();
    let env = env_in(dir.path(), 1);
    // Keep the directory for the length of the process; the test only needs it to exist.
    std::mem::forget(dir);
    env
}

#[test]
fn protect_branch_stops_ordinary_merges_but_not_admins() {
    let f = fixture();
    team(&f);
    let base = authz::get(&f.env).unwrap();
    let params = authz::ProtectParams {
        repo: None,
        target: "/trunk".into(),
        admin_group: "admins".into(),
        writable: vec!["src".into()],
        restricted_groups: vec!["dev".into()],
    };
    let text = authz::protect_text(&base.text, &params).unwrap();
    let pv = authz::preview(&f.env, &text, Some(&base.sha256)).unwrap();
    assert!(pv.valid && !pv.locked_out && pv.diff.contains("+[/trunk]"));
    authz::save_text(&f.env, &text, SaveOptions { base_sha: Some(&base.sha256), check_lockout: true }).unwrap();

    // svnserve reads authz on every connection: an ordinary merge commit is refused...
    let (ok, out) = merge_commit(&f, ("dev1", DEV_PW), "wc-dev");
    assert!(!ok && out.contains("E220004"), "{out}");
    // ...an administrator's succeeds...
    let (ok, out) = merge_commit(&f, ("root1", ADMIN_PW), "wc-admin");
    assert!(ok, "{out}");
    // ...and an ordinary commit in a directory left writable still works.
    let u = url(&f.env, "proj");
    let (ok, out) = client("svnmucc", Some(("dev1", DEV_PW)), &["-m", "work", "put", "/dev/null", &format!("{u}/trunk/src/x.txt")]);
    assert!(ok, "{out}");
    let (ok, out) = client("svnmucc", Some(("dev1", DEV_PW)), &["-m", "root", "put", "/dev/null", &format!("{u}/trunk/y.txt")]);
    assert!(!ok && out.contains("E220004"), "{out}");
}

#[test]
fn read_only_authz_refuses_commits() {
    let f = fixture();
    team(&f);
    let u = url(&f.env, "proj");
    let put = |user: (&str, &str), name: &str| client("svnmucc", Some(user), &["-m", "x", "put", "/dev/null", &format!("{u}/trunk/{name}")]);
    assert!(put(("dev1", DEV_PW), "one.txt").0);
    // dev becomes read-only; the administrator keeps write access.
    // (dev can still write in /branches, so the refusal comes from the path rule: E220004.)
    let ro = "[groups]\nadmins = root1\ndev = dev1\n\n[/]\n@admins = rw\n@dev = r\n\n[/branches]\n@dev = rw\n";
    authz::save_text(&f.env, ro, SaveOptions { base_sha: None, check_lockout: true }).unwrap();
    let (ok, out) = put(("dev1", DEV_PW), "two.txt");
    assert!(!ok && out.contains("E220004"), "{out}");
    assert!(put(("root1", ADMIN_PW), "three.txt").0);
    // With no write access anywhere svnserve refuses the whole commit up front (E170001).
    let all_ro = "[groups]\nadmins = root1\ndev = dev1\n\n[/]\n@admins = rw\n@dev = r\n";
    authz::save_text(&f.env, all_ro, SaveOptions { base_sha: None, check_lockout: true }).unwrap();
    let (ok, out) = put(("dev1", DEV_PW), "two.txt");
    assert!(!ok && (out.contains("E220004") || out.contains("E170001")), "{out}");
    // Reading still works.
    assert!(client("svn", Some(("dev1", DEV_PW)), &["ls", &u]).0);
    // Rolling back brings write access back.
    let backups = authz::backups(&f.env).unwrap();
    let original = backups.iter().find(|b| authz::backup_text(&f.env, &b.id).unwrap() == TEAM_AUTHZ).unwrap();
    authz::rollback(&f.env, &original.id, None).unwrap();
    assert!(put(("dev1", DEV_PW), "four.txt").0);
}

// ------------------------------------------------------------------ hooks

fn merge_guard_config() -> HookConfig {
    HookConfig {
        admins: vec!["root1".into()],
        protected: vec!["/trunk".into()],
        message: "只有管理员可以合并到 trunk。$(touch PWNED) 'quoted' `x`".into(),
    }
}

#[test]
fn merge_guard_hook_end_to_end() {
    let f = fixture();
    team(&f);
    let hooks_dir = f.env.repo_path("proj").join("hooks");
    // The repository already has a pre-commit of its own.
    let legacy = "#!/bin/sh\ncase \"$(/usr/bin/env svnlook log -t \"$2\" \"$1\" 2>/dev/null)\" in *BADMSG*) echo legacy-hook-says-no >&2; exit 1;; esac\nexit 0\n";
    let original = legacy.replace("/usr/bin/env svnlook", &tool("svnlook"));
    std::fs::write(hooks_dir.join("pre-commit"), &original).unwrap();
    f.env.node.set_executable(&hooks_dir.join("pre-commit")).unwrap();

    let st = hooks::status(&f.env, "proj").unwrap();
    assert!(!st.installed && st.existing_pre_commit.as_deref() == Some("pre-commit"));
    let cfg = merge_guard_config();
    let pv = hooks::preview(&f.env, "proj", &cfg).unwrap();
    assert_eq!(pv.files.len(), 3);
    assert!(pv.files[0].content.starts_with("#!/bin/sh"));
    assert_eq!(pv.existing_pre_commit.as_deref(), Some("pre-commit"));
    assert!(!hooks_dir.join("opensvn-merge-guard.sh").exists(), "preview writes nothing");

    let st = hooks::install(&f.env, "proj", &cfg).unwrap();
    assert!(st.installed);
    assert_eq!(st.config.as_ref().unwrap(), &cfg);
    assert_eq!(st.chained_original.as_deref(), Some("pre-commit.local"));
    assert!(st.backups.iter().any(|b| b.starts_with("pre-commit.bak-")));
    assert_eq!(std::fs::read_to_string(hooks_dir.join("pre-commit.local")).unwrap(), original);
    // The message is data, never code.
    let (back, _) = hooks::parse_unix_conf(&std::fs::read_to_string(hooks_dir.join("opensvn-merge-guard.conf")).unwrap()).unwrap();
    assert_eq!(back.message, cfg.message);

    // An ordinary account merging into trunk: refused by the hook, message as it is.
    let (ok, out) = merge_commit(&f, ("dev1", DEV_PW), "wc-dev");
    assert!(!ok && out.contains("E165001"), "{out}");
    assert!(out.contains(&cfg.message), "{out}");
    assert!(!f.env.root().join("PWNED").exists() && !Path::new("PWNED").exists());
    // An administrator merging: fine.
    let (ok, out) = merge_commit(&f, ("root1", ADMIN_PW), "wc-admin");
    assert!(ok, "{out}");
    // Ordinary commits are not touched, and the original hook still runs after the guard.
    let u = url(&f.env, "proj");
    let put = |msg: &str, name: &str| client("svnmucc", Some(("dev1", DEV_PW)), &["-m", msg, "put", "/dev/null", &format!("{u}/trunk/{name}")]);
    assert!(put("plain work", "p1.txt").0);
    let (ok, out) = put("this is BADMSG", "p2.txt");
    assert!(!ok && out.contains("legacy-hook-says-no"), "{out}");
    // A cherry-pick into a subdirectory (mergeinfo on trunk/src), and a copy from another branch.
    let (ok, out) = client("svnmucc", Some(("dev1", DEV_PW)), &["-m", "pick", "propset", "svn:mergeinfo", "/branches/b1/feature.txt:3", &format!("{u}/trunk/src")]);
    assert!(!ok && out.contains("E165001"), "{out}");
    let (ok, out) = client("svnmucc", Some(("dev1", DEV_PW)), &["-m", "copy", "cp", "HEAD", &format!("{u}/branches/b1/feature.txt"), &format!("{u}/trunk/copied.txt")]);
    assert!(!ok && out.contains("E165001"), "{out}");
    // Moving inside trunk, and working in a branch, are fine.
    let (ok, out) = client("svnmucc", Some(("dev1", DEV_PW)), &["-m", "move", "mv", &format!("{u}/trunk/p1.txt"), &format!("{u}/trunk/p1-moved.txt")]);
    assert!(ok, "{out}");
    let (ok, out) = client("svnmucc", Some(("dev1", DEV_PW)), &["-m", "sync", "propset", "svn:mergeinfo", "/trunk:2", &format!("{u}/branches/b1")]);
    assert!(ok, "mergeinfo outside the protected path is allowed: {out}");

    // Self test: three test transactions, no new revisions.
    let rev = youngest(&f.env, "proj");
    let report = hooks::selftest(&f.env, "proj").unwrap();
    assert_eq!(report.method, "svnmucc");
    assert!(report.ok, "{report:?}");
    assert_eq!(report.cases.len(), 3);
    let verdicts: Vec<&str> = report.cases.iter().map(|c| c.actual.as_deref().unwrap()).collect();
    assert_eq!(verdicts, vec!["reject", "allow", "allow"]);
    assert_eq!(youngest(&f.env, "proj"), rev, "the self test makes no revision");

    // A config the server cannot read: every commit is refused, and the self test says so.
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let conf = hooks_dir.join("opensvn-merge-guard.conf");
        std::fs::set_permissions(&conf, std::fs::Permissions::from_mode(0o000)).unwrap();
        let report = hooks::selftest(&f.env, "proj").unwrap();
        assert!(!report.ok, "{report:?}");
        std::fs::set_permissions(&conf, std::fs::Permissions::from_mode(0o644)).unwrap();
    }

    // Uninstall: everything as before.
    let st = hooks::uninstall(&f.env, "proj").unwrap();
    assert!(!st.installed && st.files.is_empty() && st.chained_original.is_none());
    assert_eq!(std::fs::read_to_string(hooks_dir.join("pre-commit")).unwrap(), original);
    assert!(!hooks_dir.join("pre-commit.local").exists() && !hooks_dir.join("opensvn-merge-guard.sh").exists());
    let (ok, out) = put("this is BADMSG", "p3.txt");
    assert!(!ok && out.contains("legacy-hook-says-no"), "the original hook is back: {out}");
    let (ok, out) = merge_commit(&f, ("dev1", DEV_PW), "wc-dev2");
    assert!(ok, "after uninstall an ordinary merge goes through: {out}");
}

#[test]
fn hook_without_a_previous_pre_commit() {
    let f = fixture();
    team(&f);
    let hooks_dir = f.env.repo_path("proj").join("hooks");
    let st = hooks::install(&f.env, "proj", &merge_guard_config()).unwrap();
    assert!(st.installed && st.chained_original.is_none() && st.existing_pre_commit.is_none());
    // Installing again keeps the chain and does not move anything.
    let st = hooks::install(&f.env, "proj", &merge_guard_config()).unwrap();
    assert!(st.installed && st.chained_original.is_none());
    let (ok, out) = merge_commit(&f, ("dev1", DEV_PW), "wc-dev");
    assert!(!ok && out.contains("E165001"), "{out}");
    hooks::uninstall(&f.env, "proj").unwrap();
    assert!(!hooks_dir.join("pre-commit").exists());
    // Uninstalling twice is harmless.
    assert!(!hooks::uninstall(&f.env, "proj").unwrap().installed);
    // A pre-commit.local OpenSvn did not make is never overwritten.
    std::fs::write(hooks_dir.join("pre-commit"), "#!/bin/sh\nexit 0\n").unwrap();
    std::fs::write(hooks_dir.join("pre-commit.local"), "mine").unwrap();
    assert!(hooks::install(&f.env, "proj", &merge_guard_config()).is_err());
    assert_eq!(std::fs::read_to_string(hooks_dir.join("pre-commit.local")).unwrap(), "mine");
    // The self test of a repository without the hook says there is nothing to test.
    std::fs::remove_file(hooks_dir.join("pre-commit.local")).unwrap();
    std::fs::remove_file(hooks_dir.join("pre-commit")).unwrap();
    assert!(!hooks::selftest(&f.env, "proj").unwrap().ok);
}

// ------------------------------------------------------------------ backups

#[test]
fn backup_restore_and_prune() {
    let f = fixture();
    team(&f);
    let noop = |_p: backup::Progress| {};
    let events = std::sync::Mutex::new(Vec::<String>::new());
    let collect = |p: backup::Progress| events.lock().unwrap().push(format!("{}:{}", p.op, p.phase));
    let rev_at_backup = youngest(&f.env, "proj");
    let b = backup::create(&f.env, "proj", "manual", &collect).unwrap();
    assert!(b.ok && b.revision == Some(rev_at_backup) && b.how == "manual" && b.size_bytes > 0);
    assert!(Path::new(&b.path).join("format").exists());
    assert!(b.path.contains("backups") && b.path.contains("proj"));
    let seen = events.lock().unwrap().clone();
    assert_eq!(seen.first().map(String::as_str), Some("backup:start"));
    assert_eq!(seen.last().map(String::as_str), Some("backup:done"));
    assert!(seen.iter().any(|s| s == "backup:copy"), "hotcopy prints progress lines");
    assert_eq!(backup::list(&f.env, Some("proj")).unwrap().len(), 1);

    // More commits, then restore.
    let u = url(&f.env, "proj");
    for i in 0..2 {
        assert!(client("svnmucc", Some(("root1", ADMIN_PW)), &["-m", "more", "put", "/dev/null", &format!("{u}/trunk/more{i}.txt")]).0);
    }
    assert_eq!(youngest(&f.env, "proj"), rev_at_backup + 2);
    let e = backup::restore(&f.env, &f.manager, "proj", &b.id, "wrong", &noop).unwrap_err();
    assert_eq!(e.kind, ErrorKind::ConfirmMismatch);
    assert_eq!(youngest(&f.env, "proj"), rev_at_backup + 2, "nothing changed");
    let pid_before = f.manager.status(&f.env).pid;
    // The records of the hooks are not in a backup; a restore keeps them.
    let logs = f.env.repo_path("proj").join("opensvn-logs");
    std::fs::create_dir_all(&logs).unwrap();
    std::fs::write(logs.join("post-lock.log"), "kept\n").unwrap();
    let result = backup::restore(&f.env, &f.manager, "proj", &b.id, "proj", &noop).unwrap();
    assert_eq!(std::fs::read_to_string(logs.join("post-lock.log")).unwrap(), "kept\n");
    assert_eq!(result.revision_before, Some(rev_at_backup + 2));
    assert_eq!(result.revision_after, Some(rev_at_backup));
    assert!(result.restarted);
    assert_eq!(youngest(&f.env, "proj"), rev_at_backup);
    let status = f.manager.status(&f.env);
    assert_eq!(status.state, "running");
    assert_ne!(status.pid, pid_before, "svnserve was stopped and started again");
    assert!(f.dir.path().join("trash").read_dir().unwrap().count() == 1, "the replaced repository is in the trash");
    assert!(client("svn", Some(("dev1", DEV_PW)), &["ls", &u]).0, "the restored repository is served");
    assert!(repos::list_names(&f.env).unwrap() == vec!["proj"], "no leftovers in the root");

    // A failed restore (bad backup) leaves the repository alone.
    let broken = backup::list(&f.env, Some("proj")).unwrap().remove(0);
    std::fs::remove_file(Path::new(&broken.path).join("format")).unwrap();
    let e = backup::restore(&f.env, &f.manager, "proj", &broken.id, "proj", &noop).unwrap_err();
    assert!(e.message.contains("仓库保持原样"), "{}", e.message);
    assert_eq!(youngest(&f.env, "proj"), rev_at_backup);
    assert!(repos::list_names(&f.env).unwrap() == vec!["proj"]);
    assert_eq!(f.manager.status(&f.env).state, "running");

    // Scheduled copies are pruned to the newest N; manual ones stay.
    for _ in 0..3 {
        backup::create(&f.env, "proj", "scheduled", &noop).unwrap();
    }
    let all = backup::list(&f.env, Some("proj")).unwrap();
    assert!(all.windows(2).all(|w| w[0].id > w[1].id), "newest first");
    assert_eq!(backup::prune_scheduled(&f.env, "proj", 2).unwrap(), 1);
    let left = backup::list(&f.env, Some("proj")).unwrap();
    assert_eq!(left.iter().filter(|b| b.how == "scheduled").count(), 2);
    assert!(left.iter().any(|b| b.how == "manual"));
    assert_eq!(backup::prune_scheduled(&f.env, "proj", 0).unwrap(), 0, "0 keeps all");
    let last = left.last().unwrap();
    backup::delete(&f.env, "proj", &last.id).unwrap();
    assert!(!Path::new(&last.path).exists());
    assert_eq!(backup::delete(&f.env, "proj", &last.id).unwrap_err().kind, ErrorKind::NotFound);
    assert_eq!(backup::delete(&f.env, "proj", "../x").unwrap_err().kind, ErrorKind::InvalidName);
    assert_eq!(backup::list(&f.env, Some("../x")).unwrap_err().kind, ErrorKind::InvalidName);
}

#[test]
fn backup_errors_are_reported() {
    let f = fixture();
    repos::create(&f.env, "r", false).unwrap();
    // The backup directory is a file, so nothing can be created in it.
    std::fs::write(f.dir.path().join("backups"), "not a directory").unwrap();
    assert!(backup::create(&f.env, "r", "manual", &|_| {}).is_err());
    assert_eq!(backup::create(&f.env, "ghost", "manual", &|_| {}).unwrap_err().kind, ErrorKind::NotFound);
}

#[test]
fn daily_schedule_runs_once_a_day() {
    let f = fixture();
    repos::create(&f.env, "a", false).unwrap();
    repos::create(&f.env, "b", false).unwrap();
    let config_dir = f.dir.path().join("config");
    let now = super::timeutil::unix_now();
    let mut cfg = f.env.cfg.clone();
    assert!(!backup::is_due(&cfg, now), "off by default");
    cfg.schedule.enabled = true;
    cfg.schedule.time = "00:00".into();
    cfg.schedule.keep = 1;
    assert!(backup::is_due(&cfg, now));
    // Stored in the config dir, as the real scheduler reads it.
    config::set(
        &config_dir,
        "local",
        &config::NodePatch {
            root: Some(cfg.root.clone()),
            backup_dir: Some(cfg.backup_dir.clone()),
            schedule: Some(config::SchedulePatch { enabled: Some(true), time: Some("00:00".into()), keep: Some(1), weekdays: None }),
            ..Default::default()
        },
    )
    .unwrap();
    let env = Env::new(f.env.node.clone(), config::get(&config_dir, "local").unwrap());
    let results = backup::run_due(&config_dir, &env, now, &|_| {});
    assert_eq!(results.len(), 2);
    assert!(results.iter().all(|r| r.ok), "{results:?}");
    let listed = backup::list(&env, None).unwrap();
    assert_eq!(listed.len(), 2);
    assert!(listed.iter().all(|b| b.how == "scheduled"));
    // Done for today.
    let env = Env::new(f.env.node.clone(), config::get(&config_dir, "local").unwrap());
    assert!(!backup::is_due(&env.cfg, now));
    assert!(backup::run_due(&config_dir, &env, now, &|_| {}).is_empty());
    assert_eq!(backup::list(&env, None).unwrap().len(), 2);
}

// ------------------------------------------------------------------ rpc layer

async fn call(ctx: &Ctx, method: &str, params: Value) -> Result<Value, crate::svn::error::CommandError> {
    super::api::dispatch(ctx, method, params).await.expect("a server method")
}

#[tokio::test]
async fn rpc_methods_take_camel_case_params() {
    let dir = tempfile::tempdir().unwrap();
    let (ctx, mut rx) = Ctx::for_test(dir.path().join("config"));
    assert!(super::api::dispatch(&ctx, "svn_status", json!({})).await.is_none());
    let port = free_port();

    let nodes = call(&ctx, "server_nodes", json!({})).await.unwrap();
    assert_eq!(nodes[0]["id"], "local");
    let root = dir.path().join("repos");
    let set = call(
        &ctx,
        "server_node_set",
        json!({ "node": "local", "patch": {
            "root": root, "port": port, "backup_dir": dir.path().join("backups"),
            "schedule": { "enabled": false, "time": "04:15", "keep": 3 } } }),
    )
    .await
    .unwrap();
    assert_eq!(set["port"], port);
    assert_eq!(set["schedule"]["time"], "04:15");
    assert_eq!(call(&ctx, "server_status", json!({ "node": "ops" })).await.unwrap_err().kind, ErrorKind::NotFound);

    let tools = call(&ctx, "server_tools", json!({})).await.unwrap();
    assert!(tools["missing"].as_array().unwrap().is_empty(), "{tools}");
    let auto = call(&ctx, "server_autostart", json!({ "node": "local" })).await.unwrap();
    assert!(auto["platform"].is_string());
    call(&ctx, "server_firewall", json!({ "node": "local" })).await.unwrap();

    let made = call(&ctx, "repo_admin_create", json!({ "node": "local", "name": "demo", "standardLayout": true })).await.unwrap();
    assert_eq!(made["youngest"], 1);
    let created = call(&ctx, "users_add", json!({ "node": "local", "name": "xu.jn" })).await.unwrap();
    let secret = created["password"].as_str().unwrap().to_string();
    let listing = call(&ctx, "users_list", json!({ "node": "local" })).await.unwrap();
    assert!(!listing.to_string().contains(&secret));
    assert_eq!(listing["users"][0]["name"], "xu.jn");
    let g = call(&ctx, "users_group_set_members", json!({ "node": "local", "name": "admins", "members": ["xu.jn"] })).await.unwrap();
    assert!(g.is_null());

    let snap = call(&ctx, "authz_get", json!({ "node": "local" })).await.unwrap();
    assert_eq!(snap["parsed"]["groups"][0]["members"][0], "xu.jn");
    let eff = call(&ctx, "authz_effective", json!({ "node": "local", "user": "xu.jn", "repo": "demo", "path": "/trunk" })).await.unwrap();
    assert_eq!(eff["access"], "rw");
    let anon = call(&ctx, "authz_effective", json!({ "node": "local", "path": "/" })).await.unwrap();
    assert_eq!(anon["access"], "");
    let edited = call(
        &ctx,
        "authz_apply_edits",
        json!({ "node": "local", "edits": [{ "path": "/trunk", "rules": [{ "principal": "*", "access": "r" }] }] }),
    )
    .await
    .unwrap();
    let preview = call(&ctx, "authz_preview", json!({ "node": "local", "text": edited, "baseSha256": snap["sha256"] })).await.unwrap();
    assert_eq!(preview["valid"], true);
    assert!(preview["diff"].as_str().unwrap().contains("+[/trunk]"));
    let saved = call(&ctx, "authz_save", json!({ "node": "local", "text": edited, "baseSha256": snap["sha256"] })).await.unwrap();
    assert!(saved["backup"].is_string());
    let stale = call(&ctx, "authz_save", json!({ "node": "local", "text": edited, "baseSha256": snap["sha256"] })).await.unwrap_err();
    assert_eq!(stale.kind, ErrorKind::AuthzChanged);
    let protect = call(
        &ctx,
        "authz_protect_preview",
        json!({ "node": "local", "target": "/trunk", "adminGroup": "admins", "writable": ["src"], "restrictedGroups": [] }),
    )
    .await
    .unwrap();
    assert!(protect["text"].as_str().unwrap().contains("[/trunk/src]"));
    assert_eq!(protect["side_effects"].as_array().unwrap().len(), 3);
    assert_eq!(call(&ctx, "authz_backups", json!({ "node": "local" })).await.unwrap().as_array().unwrap().len(), 2);
    let parsed = call(&ctx, "authz_parse", json!({ "text": "[/]\n* = r\n" })).await.unwrap();
    assert_eq!(parsed["sections"][0]["rules"][0]["access"], "r");

    let cfg = json!({ "admins": ["xu.jn"], "protected": ["/trunk"], "message": "请联系管理员" });
    let hp = call(&ctx, "hook_preview", json!({ "node": "local", "repo": "demo", "config": cfg })).await.unwrap();
    assert_eq!(hp["files"].as_array().unwrap().len(), 3);
    let hs = call(&ctx, "hook_install", json!({ "node": "local", "repo": "demo", "config": cfg })).await.unwrap();
    assert_eq!(hs["installed"], true);
    let st = call(&ctx, "hook_selftest", json!({ "node": "local", "repo": "demo" })).await.unwrap();
    assert_eq!(st["ok"], true, "{st}");
    assert_eq!(call(&ctx, "hook_uninstall", json!({ "node": "local", "repo": "demo" })).await.unwrap()["installed"], false);

    let b = call(&ctx, "backup_create", json!({ "node": "local", "repo": "demo" })).await.unwrap();
    assert_eq!(b["revision"], 1);
    let mut saw_progress = false;
    while let Ok(line) = rx.try_recv() {
        let v: Value = serde_json::from_str(&line).unwrap();
        if v["event"] == "svn-progress" && v["payload"]["op"] == "backup" {
            saw_progress = true;
            assert!(!line.contains(&secret));
        }
    }
    assert!(saw_progress);
    let id = b["id"].as_str().unwrap();
    assert_eq!(call(&ctx, "backup_list", json!({ "node": "local", "repo": "demo" })).await.unwrap().as_array().unwrap().len(), 1);
    let e = call(&ctx, "backup_restore", json!({ "node": "local", "repo": "demo", "id": id, "confirm": "nope" })).await.unwrap_err();
    assert_eq!(e.kind, ErrorKind::ConfirmMismatch);
    call(&ctx, "backup_delete", json!({ "node": "local", "repo": "demo", "id": id })).await.unwrap();

    let urls = call(&ctx, "repo_admin_url", json!({ "node": "local", "name": "demo" })).await.unwrap();
    assert!(urls["local"].as_str().unwrap().ends_with(&format!(":{port}/demo")));
    let info = call(&ctx, "repo_admin_info", json!({ "node": "local", "name": "demo" })).await.unwrap();
    assert!(info["fs_format"].is_number());
    let e = call(&ctx, "repo_admin_delete", json!({ "node": "local", "name": "demo", "confirm": "x" })).await.unwrap_err();
    assert_eq!(e.kind, ErrorKind::ConfirmMismatch);
    let listing = call(&ctx, "repo_admin_list", json!({ "node": "local" })).await.unwrap();
    assert_eq!(listing[0]["name"], "demo");
    let started = call(&ctx, "server_start", json!({ "node": "local" })).await.unwrap();
    assert_eq!(started["state"], "running");
    let stopped = call(&ctx, "server_stop", json!({ "node": "local" })).await.unwrap();
    assert_eq!(stopped["state"], "stopped");
}

#[test]
fn address_parsing() {
    let ifconfig = "lo0: flags=8049<UP>\n\tinet 127.0.0.1 netmask 0xff000000\n\tinet6 ::1 prefixlen 128\nen0: flags=8863\n\tinet 192.168.1.23 netmask 0xffffff00 broadcast 192.168.1.255\n\tinet 169.254.3.4 netmask 0xffff0000\n\tinet 10.0.0.5 netmask 0xff000000\n";
    assert_eq!(svnserve::parse_ifconfig(ifconfig), vec!["192.168.1.23", "10.0.0.5"]);
    let ipconfig = "Ethernet adapter:\n   IPv4 Address. . . . . . . . . . . : 192.168.1.50\n   Subnet Mask . . . : 255.255.255.0\n   IPv4 地址 . . . . . . . . . . . . : 10.1.2.3(首选)\n";
    assert_eq!(svnserve::parse_ipconfig(ipconfig), vec!["192.168.1.50", "10.1.2.3"]);
    assert!(svnserve::is_svn_greeting("( success ( 2 2 ( ) ( edit-pipeline svndiff1 ) ) )"));
    assert!(!svnserve::is_svn_greeting("HTTP/1.1 400"));
    assert_eq!(svnserve::base_url("127.0.0.1", 3690), "svn://127.0.0.1");
    assert_eq!(svnserve::base_url("127.0.0.1", 3691), "svn://127.0.0.1:3691");
}

#[test]
fn tools_are_found_with_versions() {
    let node = super::node::LocalNode::new();
    let report = super::tools::report(&node, true);
    assert!(report.missing.is_empty(), "{:?}", report.missing);
    let svnserve = report.tools.iter().find(|t| t.name == "svnserve").unwrap().found.clone().unwrap();
    assert!(svnserve.version.starts_with('1'), "{}", svnserve.version);
    assert!(Path::new(&svnserve.path).is_absolute());
}

// ------------------------------------------------------------------ batch fixes

#[test]
fn path_kinds_lists_each_folder_once_and_nothing_below_a_missing_one() {
    let mut calls = Vec::new();
    let mut ask = |paths: &[String]| {
        calls.clear();
        let got = repos::kinds_by_listing(paths, |dir| {
            calls.push(dir.to_string());
            Ok(Some([("trunk".to_string(), "dir")].into_iter().collect()))
        })
        .unwrap();
        (got, calls.clone())
    };
    // 1000 paths whose first folder is not there: the root is listed, once.
    let missing: Vec<String> = (0..1000).map(|i| format!("/gone{i}/deeper/{i}")).collect();
    let (got, calls_made) = ask(&missing);
    assert!(got.iter().all(|k| k.kind.is_none()));
    assert_eq!(calls_made, vec!["/"]);
    let shared: Vec<String> = ["/trunk/a", "/trunk/b", "/trunk/trunk", "/trunk/x/y"].map(String::from).to_vec();
    assert_eq!(ask(&shared).1, vec!["/", "/trunk"]);
}

#[test]
fn listing_escapes_are_put_back_or_refused() {
    let got = repos::parse_listing("/\n {U+4E2D}{U+6587}/\n a{U+1F600}.txt\n {a}/\n {U+12}/\n {U+zzzz}\n {U+D800}\n").unwrap();
    let names: Vec<(&str, &str)> = got.iter().map(|(n, k)| (n.as_str(), *k)).collect();
    assert_eq!(
        names,
        [("中文", "dir"), ("a😀.txt", "file"), ("{a}", "dir"), ("{U+12}", "dir"), ("{U+zzzz}", "file"), ("{U+D800}", "file")]
    );
    assert!(repos::parse_listing("/\n ?\\228?\\184?\\173/\n").is_err());
}

/// What a node without a UTF-8 locale (CentOS 7 has no C.UTF-8) answers, from the real svnlook.
#[cfg(unix)]
#[test]
fn path_kinds_without_a_utf8_locale_never_takes_a_folder_for_missing() {
    let f = fixture();
    repos::create(&f.env, "proj", false).unwrap();
    let repo = f.env.repo_path("proj");
    let u = super::env::file_url(&repo);
    let (ok, text) = client(
        "svnmucc",
        Some(("anyone", "x")),
        &["-m", "seed", "mkdir", &format!("{u}/中文"), "mkdir", &format!("{u}/中文/子"), "mkdir", &format!("{u}/é"), "mkdir", &format!("{u}/{{a}}")],
    );
    assert!(ok, "{text}");
    let ask = |path: &str| {
        repos::kinds_by_listing(&[path.to_string()], |dir| {
            let out = Command::new(tool("svnlook")).env("LC_ALL", "C").args(["tree", "--non-recursive"]).arg(&repo).arg(dir).output().unwrap();
            if out.status.success() {
                return Ok(Some(repos::parse_listing(&String::from_utf8_lossy(&out.stdout))?.into_iter().collect()));
            }
            let text = String::from_utf8_lossy(&out.stderr).into_owned();
            if text.contains("E160013") {
                return Ok(None);
            }
            Err(crate::svn::error::CommandError::other(text))
        })
        .map(|k| k[0].kind)
    };
    assert_eq!(ask("/中文").unwrap(), Some("dir"));
    assert_eq!(ask("/{a}").unwrap(), Some("dir"));
    assert_eq!(ask("/nope").unwrap(), None);
    // Listing below it needs the name as an argument, which this locale cannot pass.
    assert!(ask("/中文/子").is_err());
    // The accent is dropped from the listing without an escape.
    assert!(ask("/é").is_err());
    // With the usual locale the same questions have answers.
    let paths = ["/中文/子", "/é", "/没有", "/也没有"].map(String::from);
    let got: Vec<_> = repos::path_kinds(&f.env, "proj", &paths).unwrap().into_iter().map(|k| k.kind).collect();
    assert_eq!(got, [Some("dir"), Some("dir"), None, None]);
}

#[test]
fn path_kinds_are_per_repository() {
    let f = fixture();
    repos::create(&f.env, "first", true).unwrap();
    repos::create(&f.env, "second", true).unwrap();
    repos::create(&f.env, "empty", false).unwrap();
    let u = super::env::file_url(&f.env.repo_path("first"));
    let file = f.dir.path().join("empty.txt");
    std::fs::write(&file, "x").unwrap();
    let (ok, text) = client(
        "svnmucc",
        Some(("anyone", "x")),
        &[
            "-m", "seed",
            "mkdir", &format!("{u}/appleTree"),
            "mkdir", &format!("{u}/appleTree/1.0"),
            "mkdir", &format!("{u}/appleTree/中文目录"),
            "put", &file.to_string_lossy(), &format!("{u}/appleTree/说明.txt"),
        ],
    );
    assert!(ok, "{text}");
    let paths: Vec<String> = ["/", "/appleTree", "/appleTree/1.0", "/appleTree/中文目录", "/appleTree/说明.txt", "/appleTree/nope", "/appleTree/说明.txt/below"]
        .map(String::from)
        .to_vec();
    let kinds = |repo: &str| -> Vec<Option<&'static str>> {
        let got = repos::path_kinds(&f.env, repo, &paths).unwrap();
        assert_eq!(got.iter().map(|k| &k.path).collect::<Vec<_>>(), paths.iter().collect::<Vec<_>>());
        got.into_iter().map(|k| k.kind).collect()
    };
    let (dir, file) = (Some("dir"), Some("file"));
    assert_eq!(kinds("first"), vec![dir, dir, dir, dir, file, None, None]);
    assert_eq!(kinds("second"), vec![dir, None, None, None, None, None, None]);
    assert_eq!(kinds("empty"), vec![dir, None, None, None, None, None, None]);
    assert!(repos::path_kinds(&f.env, "missing", &paths).is_err());
    assert!(repos::path_kinds(&f.env, "first", &["/a/../b".to_string()]).is_err());
}

#[test]
fn repository_tree_lists_one_level_of_directories() {
    let f = fixture();
    repos::create(&f.env, "proj", true).unwrap();
    repos::create(&f.env, "empty", false).unwrap();
    let top: Vec<String> = repos::tree(&f.env, "proj", "/").unwrap().into_iter().map(|e| e.path).collect();
    assert_eq!(top, vec!["/branches", "/tags", "/trunk"]);
    // Files and deeper levels are left out.
    let u = super::env::file_url(&f.env.repo_path("proj"));
    let file = f.dir.path().join("empty.txt");
    std::fs::write(&file, "x").unwrap();
    let (ok, text) = client(
        "svnmucc",
        Some(("anyone", "x")),
        &["-m", "seed", "put", &file.to_string_lossy(), &format!("{u}/trunk/README.md"), "mkdir", &format!("{u}/trunk/src"), "mkdir", &format!("{u}/trunk/src/deep")],
    );
    assert!(ok, "{text}");
    let sub = repos::tree(&f.env, "proj", "/trunk").unwrap();
    assert_eq!(sub.iter().map(|e| (e.name.as_str(), e.path.as_str())).collect::<Vec<_>>(), vec![("src", "/trunk/src")]);
    assert!(repos::tree(&f.env, "proj", "/nope").unwrap().is_empty());
    assert!(repos::tree(&f.env, "empty", "/").unwrap().is_empty());
    assert!(repos::tree(&f.env, "proj", "/a/../b").is_err());
    assert!(repos::tree(&f.env, "missing", "/").is_err());
}

#[cfg(unix)]
#[test]
fn hook_permission_problems_are_found_and_fixed() {
    use std::os::unix::fs::PermissionsExt;
    let f = fixture();
    team(&f);
    hooks::install(&f.env, "proj", &merge_guard_config()).unwrap();
    assert!(hooks::status(&f.env, "proj").unwrap().permission_issues.is_empty());
    let dir = f.env.repo_path("proj").join("hooks");
    let set = |name: &str, mode: u32| std::fs::set_permissions(dir.join(name), std::fs::Permissions::from_mode(mode)).unwrap();
    let mode = |name: &str| std::fs::metadata(dir.join(name)).unwrap().permissions().mode() & 0o777;
    set(hooks::CONF_NAME, 0o600);
    set(hooks::GUARD_SH, 0o644);
    let issues = hooks::status(&f.env, "proj").unwrap().permission_issues;
    assert_eq!(issues, vec![hooks::GUARD_SH.to_string(), hooks::CONF_NAME.to_string()]);
    let fixed = hooks::fix_permissions(&f.env, "proj").unwrap();
    assert_eq!(fixed.len(), 2);
    assert_eq!((mode(hooks::GUARD_SH), mode(hooks::CONF_NAME), mode("pre-commit")), (0o755, 0o644, 0o755));
    assert!(hooks::status(&f.env, "proj").unwrap().permission_issues.is_empty());
    assert!(hooks::fix_permissions(&f.env, "proj").unwrap().is_empty(), "nothing left to fix");
}

#[test]
fn schedule_can_be_limited_to_weekdays() {
    use super::timeutil::{local_civil, weekday_of};
    let now = super::timeutil::unix_now();
    let today = weekday_of(&local_civil(now));
    // 1970-01-01 was a Thursday, 2026-12-19 a Saturday.
    assert_eq!(weekday_of(&super::timeutil::civil_from_unix(0)), 4);
    assert_eq!(weekday_of(&super::timeutil::civil_from_unix(super::timeutil::days_from_civil(2026, 12, 19) * 86400)), 6);
    let mut cfg = config::default_local();
    cfg.schedule.enabled = true;
    cfg.schedule.time = "00:00".into();
    assert!(backup::is_due(&cfg, now), "empty list means every day");
    cfg.schedule.weekdays = vec![(today + 1) % 7];
    assert!(!backup::is_due(&cfg, now));
    cfg.schedule.weekdays = vec![(today + 1) % 7, today];
    assert!(backup::is_due(&cfg, now));
}

#[test]
fn listening_on_this_computer_only_hides_the_lan_addresses() {
    let mut f = fixture();
    f.env.cfg.listen = "local".into();
    assert_eq!(f.env.cfg.listen_host(), "127.0.0.1");
    repos::create(&f.env, "proj", false).unwrap();
    users::add_user(&f.env, "u1", Some("pw-u1-1234")).unwrap();
    authz::save_text(&f.env, "[groups]\n\n[/]\n* = rw\n", SaveOptions { base_sha: None, check_lockout: false }).unwrap();
    let st = f.manager.start(&f.env).unwrap();
    assert_eq!(st.state, "running");
    assert!(st.lan_urls.is_empty() && st.lan_addresses.is_empty());
    let (ok, text) = client("svn", Some(("u1", "pw-u1-1234")), &["ls", &url(&f.env, "proj")]);
    assert!(ok, "{text}");
    f.manager.stop(&f.env).unwrap();
}

#[test]
fn a_tool_directory_is_searched_first() {
    let node = super::node::LocalNode::new();
    let svnserve = super::tools::find(&node, "svnserve", false).unwrap();
    let dir = Path::new(&svnserve.path).parent().unwrap().to_string_lossy().into_owned();
    // A directory without the tools falls back to the usual places; one with them is used.
    let empty = tempfile::tempdir().unwrap();
    super::tools::set_search_dir(&empty.path().to_string_lossy());
    assert!(super::tools::find(&node, "svnserve", true).is_some());
    super::tools::set_search_dir(&dir);
    assert_eq!(super::tools::find(&node, "svnserve", true).unwrap().path, svnserve.path);
    super::tools::set_search_dir("");
}

#[test]
fn changing_a_role_shows_both_the_removed_and_the_added_line() {
    let base = "[groups]\ndev = a\n\n[/]\n@dev = r\n\n[/trunk]\n@dev = rw\n\n[/tags]\n@dev = r\n";
    let edits: Vec<authz::RuleEdit> =
        serde_json::from_value(json!([{ "path": "/trunk", "rules": [{ "principal": "@dev", "access": "r" }] }])).unwrap();
    let out = authz::apply_edits(base, &edits).unwrap();
    let diff = authz::unified_diff(base, &out);
    assert!(diff.lines().any(|l| l == "-@dev = rw"), "{diff}");
    assert!(diff.lines().any(|l| l == "+@dev = r"), "{diff}");
    // The section keeps its place in the file.
    assert!(out.find("[/trunk]").unwrap() < out.find("[/tags]").unwrap(), "{out}");
}

// ------------------------------------------------------------------ disable, personal access, notes, verify

fn names_of(f: &Fixture) -> Vec<(String, bool)> {
    users::overview(&f.env).unwrap().users.into_iter().map(|u| (u.name, u.disabled)).collect()
}

fn put_authz(env: &Env, text: &str) {
    std::fs::create_dir_all(env.conf_dir()).unwrap();
    std::fs::write(env.authz_path(), text).unwrap();
}

fn set_conf(env: &Env, repo: &str, text: &str) {
    std::fs::write(env.repo_path(repo).join("conf/svnserve.conf"), text).unwrap();
}

#[test]
fn a_disabled_account_cannot_log_in_until_it_is_enabled_again() {
    let f = fixture();
    team(&f);
    let u = url(&f.env, "proj");
    let before = f.env.read_text(&f.env.passwd_path()).unwrap();

    let off = users::disable(&f.env, "DEV1").unwrap();
    assert_eq!((off.name.as_str(), off.disabled), ("dev1", true));
    assert!(off.sasl_repos.is_empty() && !serde_json::to_string(&off).unwrap().contains(DEV_PW));
    let file = f.env.read_text(&f.env.passwd_path()).unwrap();
    assert_eq!(file, before.replace("dev1 = ", "# OPENSVN-DISABLED dev1 = "));
    let (ok, text) = client("svn", Some(("dev1", DEV_PW)), &["ls", &u]);
    assert!(!ok && text.contains("E170001"), "{text}");
    // Still listed, still in its groups; disabling twice changes nothing.
    let overview = users::overview(&f.env).unwrap();
    let dev = overview.users.iter().find(|x| x.name == "dev1").unwrap();
    assert!(dev.disabled && dev.groups == vec!["dev"]);
    users::disable(&f.env, "dev1").unwrap();
    assert_eq!(names_of(&f), vec![("root1".to_string(), false), ("dev1".to_string(), true)]);
    assert_eq!(users::add_user(&f.env, "Dev1", Some("Other-pw-1")).unwrap_err().kind, ErrorKind::DuplicateName);
    // A disabled account may stay a group member when the group is edited.
    users::set_members(&f.env, "dev", &["dev1".into()]).unwrap();

    users::enable(&f.env, "dev1").unwrap();
    assert_eq!(f.env.read_text(&f.env.passwd_path()).unwrap(), before);
    let (ok, text) = client("svn", Some(("dev1", DEV_PW)), &["ls", &u]);
    assert!(ok, "{text}");

    // A new password keeps the account disabled; removing works on a disabled account.
    users::disable(&f.env, "dev1").unwrap();
    users::reset_password(&f.env, "dev1", Some("Next-pw-31415")).unwrap();
    assert_eq!(names_of(&f)[1], ("dev1".to_string(), true));
    let (ok, _) = client("svn", Some(("dev1", "Next-pw-31415")), &["ls", &u]);
    assert!(!ok);
    users::enable(&f.env, "dev1").unwrap();
    let (ok, text) = client("svn", Some(("dev1", "Next-pw-31415")), &["ls", &u]);
    assert!(ok, "{text}");
    users::disable(&f.env, "dev1").unwrap();
    users::remove_user(&f.env, "dev1").unwrap();
    assert_eq!(names_of(&f), vec![("root1".to_string(), false)]);
    assert!(!f.env.read_text(&f.env.passwd_path()).unwrap().contains("dev1"));
    assert_eq!(users::disable(&f.env, "dev1").unwrap_err().kind, ErrorKind::NotFound);
    assert_eq!(users::enable(&f.env, "nobody").unwrap_err().kind, ErrorKind::NotFound);
    f.manager.stop(&f.env).unwrap();
}

#[test]
fn the_last_writer_cannot_be_disabled_and_disabled_accounts_do_not_count() {
    let f = fixture();
    repos::create(&f.env, "a", false).unwrap();
    repos::create(&f.env, "b", false).unwrap();
    repos::create(&f.env, "s", false).unwrap();
    users::add_user(&f.env, "u1", Some(ADMIN_PW)).unwrap();
    users::add_user(&f.env, "u2", Some(DEV_PW)).unwrap();
    // `* = rw` on b: any enabled account will do, there.
    put_authz(&f.env, "[groups]\nteam = u1\n\n[a:/]\n@team = rw\n\n[b:/]\n* = rw\n\n[s:/]\nu1 = rw\n");
    set_conf(&f.env, "s", &format!("{}[sasl]\nuse-sasl = true\n", repos::svnserve_conf_text()));
    let e = users::disable(&f.env, "u1").unwrap_err();
    assert_eq!(e.kind, ErrorKind::AuthzLockedOut);
    assert!(e.message.contains('a') && !e.message.contains(ADMIN_PW), "{}", e.message);
    assert!(!names_of(&f)[0].1);
    let off = users::disable(&f.env, "u2").unwrap();
    assert_eq!(off.sasl_repos, ["s"]);

    // With u2 disabled, rules that only leave u2 (directly or through a group) lock the repository.
    for text in ["[groups]\nteam = u2\n\n[/]\n@team = rw\n", "[/]\nu2 = rw\n"] {
        let pv = authz::preview(&f.env, text, None).unwrap();
        assert!(pv.locked_out, "{text}");
        let e = authz::save_text(&f.env, text, SaveOptions { base_sha: None, check_lockout: true }).unwrap_err();
        assert_eq!(e.kind, ErrorKind::AuthzLockedOut);
    }
    users::enable(&f.env, "u2").unwrap();
    assert!(!authz::preview(&f.env, "[/]\nu2 = rw\n", None).unwrap().locked_out);
}

#[test]
fn personal_access_over_all_repositories() {
    let f = fixture();
    for r in ["mix", "ro", "no", "own"] {
        repos::create(&f.env, r, false).unwrap();
    }
    users::add_user(&f.env, "dev1", Some(DEV_PW)).unwrap();
    let text = "[groups]\ndev = dev1\n\n[/]\n@dev = rw\n\n[/secret]\n* =\n\n[mix:/trunk]\n@dev = r\n\n[mix:/trunk/src]\ndev1 = rw\n\n[ro:/]\n@dev = r\n\n[ro:/secret]\ndev1 = r\n\n[no:/]\ndev1 =\n\n[no:/secret]\n* =\n";
    put_authz(&f.env, text);
    set_conf(&f.env, "own", "[general]\nauth-access = read\nanon-access = none\npassword-db = ../../conf/passwd\n");
    let got = super::access::user_access(&f.env, "Dev1").unwrap();
    assert_eq!((got.name.as_str(), got.disabled), ("dev1", false));
    let repo = |n: &str| got.repos.iter().find(|r| r.repo == n).unwrap();
    let mix = repo("mix");
    assert_eq!((mix.judged_by, mix.access.as_str(), mix.summary), ("authz", "rw", "mixed"));
    let root = mix.source.as_ref().unwrap();
    assert_eq!((root.section_path.as_str(), root.scope, root.rules[0].principal.as_str()), ("/", "global", "@dev"));
    let paths: Vec<(&str, &str, &str)> =
        mix.paths.iter().map(|p| (p.path.as_str(), p.access.as_str(), p.source.as_ref().unwrap().scope)).collect();
    assert_eq!(paths, [("/secret", "", "global"), ("/trunk", "r", "repo")]);
    assert_eq!(mix.paths.iter().map(|p| p.own_section).collect::<Vec<_>>(), [false, true]);
    let ro = repo("ro");
    assert_eq!((ro.access.as_str(), ro.summary, ro.paths.len()), ("r", "r", 0));
    let none = repo("no");
    assert_eq!((none.access.as_str(), none.summary), ("", "none"));
    let own = repo("own");
    assert_eq!((own.judged_by, own.access.as_str(), own.summary), ("server_conf", "r", "r"));
    assert_eq!((own.auth_access.as_str(), own.anon_access.as_str()), ("read", "none"));
    assert!(own.source.is_none() && own.paths.is_empty());
    // The same answers as the single question.
    let parsed = parsed(text);
    for r in got.repos.iter().filter(|r| r.judged_by == "authz") {
        assert_eq!(authz::effective(&parsed, Some("dev1"), &r.repo, "/").access, r.access);
        for p in &r.paths {
            assert_eq!(authz::effective(&parsed, Some("dev1"), &r.repo, &p.path).access, p.access);
        }
    }
    users::disable(&f.env, "dev1").unwrap_err();
    users::add_user(&f.env, "boss", Some(ADMIN_PW)).unwrap();
    put_authz(&f.env, &format!("{text}\n[own:/]\nboss = rw\n"));
    assert_eq!(super::access::user_access(&f.env, "boss").unwrap().name, "boss");
    assert_eq!(super::access::user_access(&f.env, "ghost").unwrap_err().kind, ErrorKind::NotFound);
}

#[test]
fn personal_access_stays_fast_with_many_accounts_repositories_and_rules() {
    let f = fixture();
    std::fs::create_dir_all(f.env.conf_dir()).unwrap();
    let mut passwd = String::from("[users]\n");
    for i in 0..200 {
        passwd.push_str(&format!("user{i} = pw{i}\n"));
    }
    std::fs::write(f.env.passwd_path(), passwd).unwrap();
    // Directories that look like repositories: svnadmin is not what is measured.
    for r in 0..60 {
        let path = f.env.repo_path(&format!("repo{r:02}"));
        std::fs::create_dir_all(path.join("db")).unwrap();
        std::fs::create_dir_all(path.join("conf")).unwrap();
        std::fs::write(path.join("format"), "5\n").unwrap();
        std::fs::write(path.join("conf/svnserve.conf"), repos::svnserve_conf_text()).unwrap();
    }
    let mut text = String::from("[groups]\n");
    for g in 0..40 {
        let members: Vec<String> = (0..10).map(|i| format!("user{}", (g * 5 + i) % 200)).collect();
        text.push_str(&format!("g{g} = {}\n", members.join(", ")));
    }
    text.push_str("[/]\n* = r\n");
    // 1000 global sections (the worst case: every repository asks all of them) of 2 rules.
    for s in 0..1000 {
        text.push_str(&format!("[/dir{}/sub{s}]\n@g{} = rw\nuser{} = r\n", s % 50, s % 40, s % 200));
    }
    put_authz(&f.env, &text);
    let started = std::time::Instant::now();
    let got = super::access::user_access(&f.env, "user7").unwrap();
    let took = started.elapsed();
    assert_eq!(got.repos.len(), 60);
    assert!(got.repos.iter().all(|r| r.summary == "mixed"));
    assert!(took < std::time::Duration::from_secs(1), "{took:?}");
}

#[test]
fn notes_are_kept_trimmed_and_removed_with_their_subject() {
    use super::notes::{self, Kind};
    let f = fixture();
    repos::create(&f.env, "r", false).unwrap();
    users::add_user(&f.env, "amy", Some("pw-amy-1")).unwrap();
    assert!(notes::get(&f.env).unwrap().users.is_empty());
    let n = notes::set(&f.env, Kind::User, "AMY", "  测试组\r\n外包  \n").unwrap();
    assert_eq!(n.users.get("amy").map(String::as_str), Some("测试组 外包"));
    notes::set(&f.env, Kind::Repo, "r", &"长".repeat(100)).unwrap();
    assert_eq!(notes::set(&f.env, Kind::Repo, "r", &"长".repeat(101)).unwrap_err().kind, ErrorKind::InvalidValue);
    assert_eq!(notes::set(&f.env, Kind::User, "nobody", "x").unwrap_err().kind, ErrorKind::NotFound);
    assert_eq!(notes::set(&f.env, Kind::Repo, "nothing", "x").unwrap_err().kind, ErrorKind::NotFound);
    assert!(notes::set(&f.env, Kind::Repo, "r", " \n ").unwrap().repos.is_empty());

    // Removed with the account and the repository.
    notes::set(&f.env, Kind::Repo, "r", "归档").unwrap();
    users::remove_user(&f.env, "amy").unwrap();
    assert!(notes::get(&f.env).unwrap().users.is_empty());
    repos::delete(&f.env, "r", "r", true).unwrap();
    assert!(notes::get(&f.env).unwrap().repos.is_empty());

    // A damaged file is not overwritten by reading or forgetting, and is copied aside before a save.
    let path = f.env.conf_dir().join(notes::NOTES_FILE);
    std::fs::write(&path, "{ broken").unwrap();
    let n = notes::get(&f.env).unwrap();
    assert!(n.users.is_empty() && n.warning.is_some());
    notes::forget(&f.env, Kind::User, "amy").unwrap();
    assert_eq!(std::fs::read_to_string(&path).unwrap(), "{ broken");
    users::add_user(&f.env, "bo", Some("pw-bo-1")).unwrap();
    assert!(notes::set(&f.env, Kind::User, "bo", "新").unwrap().warning.is_none());
    let copy = std::fs::read_dir(f.env.conf_dir())
        .unwrap()
        .flatten()
        .find(|e| e.file_name().to_string_lossy().starts_with("opensvn-notes.json.bad-"))
        .expect("the damaged file is kept");
    assert_eq!(std::fs::read_to_string(copy.path()).unwrap(), "{ broken");
}

/// A repository with three commits, each adding a file of its own.
fn three_commits(f: &Fixture, repo: &str) {
    repos::create(&f.env, repo, false).unwrap();
    for i in 1..=3 {
        let file = f.dir.path().join(format!("data{i}"));
        std::fs::write(&file, format!("revision {i}\n{}", "some content to damage\n".repeat(50 + i))).unwrap();
        let (ok, text) = client(
            "svnmucc",
            None,
            &["-m", "c", "put", &file.to_string_lossy(), &format!("{}/f{i}", super::env::file_url(&f.env.repo_path(repo)))],
        );
        assert!(ok, "{text}");
    }
}

fn damage(repo: &Path, revision: u64) {
    let file = repo.join(format!("db/revs/0/{revision}"));
    let mut perms = std::fs::metadata(&file).unwrap().permissions();
    #[allow(clippy::permissions_set_readonly_false)]
    perms.set_readonly(false);
    std::fs::set_permissions(&file, perms).unwrap();
    let mut bytes = std::fs::read(&file).unwrap();
    for b in &mut bytes[40..46] {
        *b = b'Z';
    }
    std::fs::write(&file, bytes).unwrap();
}

#[test]
fn a_damaged_repository_and_backup_report_the_version() {
    use super::verify;
    let f = fixture();
    three_commits(&f, "r");
    let mut events = Vec::new();
    let good = verify::repository(&f.env, "r", &mut |p| events.push((p.phase, p.revision, p.total))).unwrap();
    assert!(good.result.ok && good.result.failed_revisions.is_empty() && good.result.message.is_empty());
    assert_eq!((good.result.revisions, good.id.clone(), good.save_error.clone()), (3, None, None));
    assert_eq!(events.first(), Some(&("start", 0, 3)));
    assert_eq!(events.last(), Some(&("done", 3, 3)));
    assert!(events.contains(&("verify", 3, 3)));

    let noop = |_p: backup::Progress| {};
    let b = backup::create(&f.env, "r", "manual", &noop).unwrap();
    damage(&f.env.repo_path("r"), 2);
    let bad = verify::repository(&f.env, "r", &mut |_| {}).unwrap();
    assert!(!bad.result.ok);
    assert_eq!(bad.result.failed_revisions, [2], "{}", bad.result.message);
    assert!(bad.result.message.contains("svnadmin: E"), "{}", bad.result.message);
    // The backup is a copy from before the damage; then damage it too.
    let fine = verify::backup(&f.env, "r", &b.id, &mut |_| {}).unwrap();
    assert!(fine.result.ok, "{}", fine.result.message);
    damage(Path::new(&b.path), 3);
    assert_eq!(verify::backup(&f.env, "r", &b.id, &mut |_| {}).unwrap().result.failed_revisions, [3]);

    let status = verify::status(&f.env).unwrap();
    assert!(status.running.is_empty());
    assert_eq!(status.repos["r"].failed_revisions, [2]);
    assert_eq!(status.backups["r"][&b.id].failed_revisions, [3]);
    assert_eq!(verify::backup(&f.env, "r", "20200101-000000", &mut |_| {}).unwrap_err().kind, ErrorKind::NotFound);
    assert_eq!(verify::backup(&f.env, "r", "../..", &mut |_| {}).unwrap_err().kind, ErrorKind::InvalidName);
    assert_eq!(verify::repository(&f.env, "none", &mut |_| {}).unwrap_err().kind, ErrorKind::NotFound);
    // Results go with what they are about.
    backup::delete(&f.env, "r", &b.id).unwrap();
    assert!(verify::status(&f.env).unwrap().backups["r"].is_empty());
    repos::delete(&f.env, "r", "r", true).unwrap();
    assert!(verify::status(&f.env).unwrap().repos.is_empty());
}

#[test]
fn a_check_blocks_delete_and_restore_and_can_be_cancelled() {
    use super::verify;
    let f = fixture();
    three_commits(&f, "r");
    let noop = |_p: backup::Progress| {};
    let b = backup::create(&f.env, "r", "scheduled", &noop).unwrap();
    let first = verify::repository(&f.env, "r", &mut |_| {}).unwrap().result;
    assert!(!verify::cancel(&f.env, "r"), "nothing runs");

    // While the repository is being checked (asked from inside the check).
    let cancelled = verify::repository(&f.env, "r", &mut |p| {
        if p.phase != "start" {
            return;
        }
        assert_eq!(verify::repository(&f.env, "r", &mut |_| {}).unwrap_err().kind, ErrorKind::ServerBusy);
        assert_eq!(verify::backup(&f.env, "r", &b.id, &mut |_| {}).unwrap_err().kind, ErrorKind::ServerBusy);
        assert_eq!(repos::delete(&f.env, "r", "r", true).unwrap_err().kind, ErrorKind::ServerBusy);
        assert_eq!(backup::restore(&f.env, &f.manager, "r", &b.id, "r", &noop).unwrap_err().kind, ErrorKind::ServerBusy);
        // Commits and backups go on.
        let (ok, text) =
            client("svnmucc", None, &["-m", "during", "mkdir", &format!("{}/d", super::env::file_url(&f.env.repo_path("r")))]);
        assert!(ok, "{text}");
        assert_eq!(verify::status(&f.env).unwrap().running.len(), 1);
        assert!(verify::cancel(&f.env, "r"));
    });
    assert_eq!(cancelled.unwrap_err().kind, ErrorKind::Cancelled);
    assert_eq!(verify::status(&f.env).unwrap().repos["r"], first, "a cancelled check changes nothing");
    assert!(verify::status(&f.env).unwrap().running.is_empty());

    // While the backup is being checked: it cannot be deleted, restored or pruned.
    let checked = verify::backup(&f.env, "r", &b.id, &mut |p| {
        if p.phase == "start" {
            assert_eq!(backup::delete(&f.env, "r", &b.id).unwrap_err().kind, ErrorKind::ServerBusy);
            assert_eq!(backup::restore(&f.env, &f.manager, "r", &b.id, "r", &noop).unwrap_err().kind, ErrorKind::ServerBusy);
            backup::create(&f.env, "r", "scheduled", &noop).unwrap();
            backup::create(&f.env, "r", "scheduled", &noop).unwrap();
            assert_eq!(backup::prune_scheduled(&f.env, "r", 1).unwrap(), 1, "the one being checked stays");
        }
    });
    assert!(checked.unwrap().result.ok);
    backup::delete(&f.env, "r", &b.id).unwrap();
}

#[cfg(unix)]
#[test]
fn cancelling_ends_the_local_process() {
    use super::node::{LocalNode, Node};
    let cancel = std::sync::atomic::AtomicBool::new(false);
    let mut pid = String::new();
    let started = std::time::Instant::now();
    let args = vec!["-c".to_string(), "echo $$; exec sleep 30".to_string()];
    let e = LocalNode::new()
        .run_cancellable(Path::new("/bin/sh"), &args, std::time::Duration::from_secs(60), &cancel, &mut |line| {
            pid = line.to_string();
            cancel.store(true, std::sync::atomic::Ordering::SeqCst);
        })
        .unwrap_err();
    assert_eq!(e.kind, ErrorKind::Cancelled);
    assert!(started.elapsed() < std::time::Duration::from_secs(10));
    assert!(!Command::new("kill").args(["-0", &pid]).output().unwrap().status.success(), "process {pid} is gone");
}

#[tokio::test]
async fn account_note_and_verify_rpcs() {
    let dir = tempfile::tempdir().unwrap();
    let (ctx, mut rx) = Ctx::for_test(dir.path().join("config"));
    let set = json!({ "node": "local", "patch": {
        "root": dir.path().join("repos"), "port": free_port(), "backup_dir": dir.path().join("backups"),
        "schedule": { "enabled": false, "time": "04:15", "keep": 3 } } });
    call(&ctx, "server_node_set", set).await.unwrap();
    call(&ctx, "repo_admin_create", json!({ "node": "local", "name": "demo", "standardLayout": true })).await.unwrap();
    for name in ["a1", "a2"] {
        call(&ctx, "users_add", json!({ "node": "local", "name": name })).await.unwrap();
    }
    let authz = "[/]\n* = rw\n";
    call(&ctx, "authz_save", json!({ "node": "local", "text": authz })).await.unwrap();
    let off = call(&ctx, "user_disable", json!({ "node": "local", "name": "a1" })).await.unwrap();
    assert_eq!(off, json!({ "name": "a1", "disabled": true, "sasl_repos": [] }));
    let list = call(&ctx, "users_list", json!({ "node": "local" })).await.unwrap();
    assert_eq!(list["users"][0]["disabled"], true);
    let acc = call(&ctx, "user_access", json!({ "node": "local", "name": "a1" })).await.unwrap();
    assert_eq!(acc["disabled"], true);
    assert_eq!(acc["repos"][0]["summary"], "rw");
    assert_eq!(acc["repos"][0]["source"]["scope"], "global");
    call(&ctx, "user_enable", json!({ "node": "local", "name": "a1" })).await.unwrap();
    let n = call(&ctx, "note_set", json!({ "node": "local", "kind": "repo", "name": "demo", "text": "主库" })).await.unwrap();
    assert_eq!(n["repos"]["demo"], "主库");
    let n = call(&ctx, "notes_get", json!({ "node": "local" })).await.unwrap();
    assert!(n["warning"].is_null() && n["users"].as_object().unwrap().is_empty());
    let v = call(&ctx, "repo_verify", json!({ "node": "local", "repo": "demo" })).await.unwrap();
    assert_eq!((v["ok"].as_bool(), v["revisions"].as_u64(), v["id"].is_null()), (Some(true), Some(1), true), "{v}");
    let b = call(&ctx, "backup_create", json!({ "node": "local", "repo": "demo" })).await.unwrap();
    let v = call(&ctx, "backup_verify", json!({ "node": "local", "repo": "demo", "id": b["id"] })).await.unwrap();
    assert_eq!(v["ok"], true);
    assert_eq!(call(&ctx, "verify_cancel", json!({ "node": "local", "repo": "demo" })).await.unwrap()["cancelled"], false);
    let s = call(&ctx, "verify_status", json!({ "node": "local" })).await.unwrap();
    assert!(s["running"].as_array().unwrap().is_empty());
    assert_eq!(s["repos"]["demo"]["ok"], true);
    let mut saw = false;
    while let Ok(line) = rx.try_recv() {
        let v: Value = serde_json::from_str(&line).unwrap();
        saw |= v["event"] == "verify-progress" && v["payload"]["repo"] == "demo" && v["payload"]["total"] == 1;
    }
    assert!(saw);
}

/// The default name of the local node is saved with the settings, in the language of that moment.
#[test]
fn saved_default_node_name_follows_the_language() {
    let dir = tempfile::tempdir().unwrap();
    let mut node = config::default_local();
    node.name = "This computer".into();
    let text = serde_json::json!({ "nodes": [node] }).to_string();
    std::fs::write(dir.path().join(config::NODES_FILE), text).unwrap();
    assert_eq!(config::load(dir.path())[0].name, "这台电脑");
}
