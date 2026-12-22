// Copying one repository's rules to others, checked with svnauthz and a real svnserve.

use std::process::Command;

use serde_json::json;

use super::bulk_users_tests::login;
use super::copy_perms::{self, CopyParams, Mode, Prefer};
use super::env::test_support::{env_in, free_port};
use super::env::Env;
use super::svnserve::Manager;
use super::{authz, repos, users};
use crate::svn::error::ErrorKind;

const TEXT: &str = "[groups]\nadmins = root1\ndev = dev1\n\n[/]\n@admins = rw\n\n# 来源\n[src:/]\n@dev = rw\nqa = r\n\n[src:/trunk]\nqa = rw\n\n[dst:/]\n# 保留\n@dev = r\nold = rw\n\n[dst:/tags]\nold = r\n";

fn fixture(text: &str) -> (tempfile::TempDir, Env) {
    let dir = tempfile::tempdir().unwrap();
    let env = env_in(dir.path(), free_port());
    repos::create(&env, "src", true).unwrap();
    repos::create(&env, "dst", false).unwrap();
    repos::create(&env, "new", false).unwrap();
    std::fs::write(env.authz_path(), text).unwrap();
    (dir, env)
}

fn params(targets: &[&str], mode: Mode, prefer: Prefer) -> CopyParams {
    CopyParams {
        node: "local".into(),
        source: "src".into(),
        targets: targets.iter().map(|s| s.to_string()).collect(),
        mode,
        prefer,
        base_sha256: None,
        confirm_clear: false,
    }
}

fn apply(env: &Env, mut p: CopyParams) -> Result<copy_perms::CopyResult, crate::svn::error::CommandError> {
    p.base_sha256 = Some(copy_perms::preview(env, &p)?.base_sha256);
    copy_perms::apply(env, &p)
}

fn access(env: &Env, user: &str, repo: &str, path: &str) -> String {
    let parsed = authz::parse(&authz::read_current(env).unwrap().0);
    assert!(parsed.errors.is_empty(), "{:?}", parsed.errors);
    authz::effective(&parsed, Some(user), repo, path).access
}

fn brief(t: &copy_perms::Target) -> Vec<String> {
    let none = |v: &Option<String>| v.clone().unwrap_or_else(|| "-".into());
    t.changes.iter().map(|c| format!("{} {} {} {}>{}", c.kind, c.path, c.principal, none(&c.before), none(&c.after))).collect()
}

#[test]
fn replace_makes_the_targets_like_the_source_and_leaves_shared_sections() {
    let (_dir, env) = fixture(TEXT);
    let pv = copy_perms::preview(&env, &params(&["dst", "new", "dst"], Mode::Replace, Prefer::Target)).unwrap();
    assert_eq!(pv.targets.len(), 2);
    assert_eq!(
        brief(&pv.targets[0]),
        ["modified / @dev r>rw", "removed / old rw>-", "added / qa ->r", "added /trunk qa ->rw", "removed /tags old r>-"]
    );
    assert_eq!(pv.targets[0].missing_paths, ["/trunk"]);
    assert_eq!(pv.shared_sections.len(), 1);
    assert!(pv.file.changed && pv.file.valid && !pv.file.locked_out && !pv.needs_confirm_clear);
    assert!(pv.file.diff.contains("+[new:/trunk]"), "{}", pv.file.diff);
    assert!(pv.targets.iter().all(|t| t.uses_authz));

    let done = apply(&env, params(&["dst", "new"], Mode::Replace, Prefer::Target)).unwrap();
    assert!(done.backup.is_some());
    let text = authz::read_current(&env).unwrap().0;
    assert!(text.contains("[/]\n@admins = rw\n\n# 来源\n[src:/]") && !text.contains("old"), "{text}");
    for repo in ["dst", "new"] {
        assert_eq!(access(&env, "dev1", repo, "/"), "rw");
        assert_eq!(access(&env, "qa", repo, "/trunk"), "rw");
    }
    // Again: nothing left to change, nothing written.
    let again = apply(&env, params(&["dst", "new"], Mode::Replace, Prefer::Target)).unwrap();
    assert!(again.backup.is_none() && again.targets.iter().all(|t| t.changes.is_empty()));

    // svnauthz agrees, when it is installed.
    if let Some(tool) = super::tools::find(env.node.as_ref(), "svnauthz", false) {
        let out = Command::new(tool.path)
            .args(["accessof", "--username", "dev1", "--repository", "new", "--path", "/"])
            .arg(env.authz_path())
            .output()
            .unwrap();
        assert_eq!(String::from_utf8_lossy(&out.stdout).trim(), "rw");
    }
}

#[test]
fn merge_keeps_the_target_or_takes_the_source_on_a_conflict() {
    for (prefer, dev) in [(Prefer::Target, "r"), (Prefer::Source, "rw")] {
        let (_dir, env) = fixture(TEXT);
        apply(&env, params(&["dst"], Mode::Merge, prefer)).unwrap();
        assert_eq!(access(&env, "dev1", "dst", "/"), dev);
        assert_eq!(access(&env, "qa", "dst", "/"), "r");
        assert_eq!(access(&env, "old", "dst", "/"), "rw");
        assert_eq!(access(&env, "old", "dst", "/tags"), "r");
        assert_eq!(access(&env, "root1", "dst", "/"), "rw");
    }
}

#[test]
fn a_copy_that_locks_a_repository_is_refused() {
    let text =
        "[groups]\nadmins = root1\n\n[src:/]\nqa = r\n\n[src:/a]\nroot1 = rw\n\n[dst:/]\n@admins = rw\n\n[new:/]\n@admins = rw\n";
    let (_dir, env) = fixture(text);
    users::add_user(&env, "root1", None).unwrap();
    let pv = copy_perms::preview(&env, &params(&["dst"], Mode::Replace, Prefer::Target)).unwrap();
    assert!(pv.file.locked_out && pv.targets[0].locked);
    let e = apply(&env, params(&["dst"], Mode::Replace, Prefer::Target)).map(|_| ()).unwrap_err();
    assert_eq!(e.kind, ErrorKind::AuthzLockedOut);
    assert_eq!(authz::read_current(&env).unwrap().0, text);
}

#[test]
fn an_empty_source_clears_only_with_the_extra_confirmation() {
    let (_dir, env) = fixture("[/]\n* = rw\n\n[dst:/]\nold = r\n");
    let pv = copy_perms::preview(&env, &params(&["dst", "new"], Mode::Replace, Prefer::Target)).unwrap();
    assert!(!pv.source_has_rules && pv.needs_confirm_clear);
    assert!(pv.targets[0].cleared && !pv.targets[1].cleared);
    let e = apply(&env, params(&["dst"], Mode::Replace, Prefer::Target)).map(|_| ()).unwrap_err();
    assert_eq!(e.kind, ErrorKind::ConfirmMismatch);
    let mut p = params(&["dst"], Mode::Replace, Prefer::Target);
    p.confirm_clear = true;
    apply(&env, p).unwrap();
    assert_eq!(authz::read_current(&env).unwrap().0, "[/]\n* = rw\n");
    // Merging nothing is no change and needs no confirmation.
    assert!(!copy_perms::preview(&env, &params(&["dst"], Mode::Merge, Prefer::Source)).unwrap().file.changed);
}

#[test]
fn names_are_exact_and_stale_or_unused_targets_are_reported() {
    let (_dir, env) = fixture("[/]\n* = rw\n\n[src:/]\nqa = r\n\n[DST:/]\nqa = rw\n");
    let fail = |source: &str, targets: &[&str]| {
        let mut p = params(targets, Mode::Merge, Prefer::Target);
        p.source = source.into();
        copy_perms::preview(&env, &p).map(|_| ()).unwrap_err()
    };
    assert_eq!(fail("src", &["src"]).kind, ErrorKind::InvalidValue);
    assert_eq!(fail("src", &[]).kind, ErrorKind::InvalidValue);
    assert_eq!(fail("src", &["none"]).kind, ErrorKind::NotFound);
    assert_eq!(fail("none", &["dst"]).kind, ErrorKind::NotFound);
    let e = fail("src", &["Dst"]);
    assert!(e.kind == ErrorKind::NotFound && e.message.contains("是不是 dst"), "{}", e.message);
    assert!(fail("SRC", &["dst"]).message.contains("是不是 src"));

    std::fs::write(env.repo_path("new").join("conf/svnserve.conf"), "[general]\nauth-access = write\n").unwrap();
    let pv = copy_perms::preview(&env, &params(&["dst", "new"], Mode::Merge, Prefer::Target)).unwrap();
    assert_eq!(pv.case_mismatch_sections, ["DST:/"]);
    assert!(pv.targets[0].uses_authz && !pv.targets[1].uses_authz);

    // A change after the preview, and apply without a preview.
    let mut p = params(&["dst"], Mode::Merge, Prefer::Target);
    assert_eq!(copy_perms::apply(&env, &p).map(|_| ()).unwrap_err().kind, ErrorKind::InvalidValue);
    p.base_sha256 = Some(pv.base_sha256);
    std::fs::write(env.authz_path(), "[/]\n* = r\n").unwrap();
    assert_eq!(copy_perms::apply(&env, &p).map(|_| ()).unwrap_err().kind, ErrorKind::AuthzChanged);
}

#[test]
fn a_copied_rule_lets_the_account_in() {
    let (dir, env) = fixture("[/]\n\n[src:/]\ndev1 = rw\n");
    users::add_user(&env, "dev1", Some("Dev1-pw-4242")).unwrap();
    let manager = Manager::new();
    manager.start(&env).unwrap();
    let config = dir.path().join("svn-config");
    assert!(!login(&env, &config, "dst", "dev1", "Dev1-pw-4242").0);
    apply(&env, params(&["dst"], Mode::Merge, Prefer::Target)).unwrap();
    let (ok, err) = login(&env, &config, "dst", "dev1", "Dev1-pw-4242");
    assert!(ok, "{err}");
    manager.stop(&env).unwrap();
}

#[tokio::test]
async fn copy_rpcs_take_camel_case_params() {
    let dir = tempfile::tempdir().unwrap();
    let (ctx, _rx) = crate::rpc::Ctx::for_test(dir.path().join("config"));
    let call = |method: &'static str, p| {
        let ctx = ctx.clone();
        async move { super::api::dispatch(&ctx, method, p).await.expect("a server method") }
    };
    let set = json!({ "node": "local", "patch": { "root": dir.path().join("repos"), "port": free_port(),
        "backup_dir": dir.path().join("backups"), "schedule": { "enabled": false, "time": "04:15", "keep": 3 } } });
    call("server_node_set", set).await.unwrap();
    for name in ["a", "b"] {
        call("repo_admin_create", json!({ "node": "local", "name": name })).await.unwrap();
    }
    std::fs::write(dir.path().join("repos/conf/authz"), "[/]\n* = rw\n\n[a:/]\nx = r\n").unwrap();
    let base = json!({ "node": "local", "source": "a", "targets": ["b"], "mode": "merge", "prefer": "source" });
    let pv = call("authz_copy_preview", base.clone()).await.unwrap();
    assert_eq!(pv["targets"][0]["changes"][0]["kind"], "added");
    assert!(pv["diff"].as_str().unwrap().contains("[b:/]"));
    let mut params = base;
    params["baseSha256"] = pv["base_sha256"].clone();
    params["confirmClear"] = json!(false);
    let done = call("authz_copy_apply", params).await.unwrap();
    assert!(done["backup"].as_str().unwrap().starts_with("authz.bak-"));
}
