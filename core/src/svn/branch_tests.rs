// Branch, tag, switch and merge tests against throw-away repositories with the standard
// trunk / branches / tags layout. Skipped when svn / svnadmin are not installed.

use std::collections::HashMap;
use std::path::Path;
use std::process::Command;

use super::branches as br;
use super::error::{CommandError, ErrorKind};
use super::executor::SvnError;
use super::net::{Credentials, NetSession};
use super::operations as ops;
use crate::snapshot::branch_ops;
use crate::snapshot::query;
use crate::snapshot::tests::{none, read, svn, tools_available, write, Fixture};

struct Repo {
    fx: Fixture,
    trunk: String,
}

impl Repo {
    fn url(&self) -> &str {
        &self.fx.url
    }
    fn trunk_url(&self) -> String {
        format!("{}/trunk", self.fx.url)
    }
    fn branch_url(&self, name: &str) -> String {
        format!("{}/branches/{name}", self.fx.url)
    }
    fn checkout(&self, url: &str, name: &str) -> String {
        let dest = self.fx.root.join(name);
        svn(&["checkout", url, dest.to_str().unwrap()], &self.fx.root);
        dest.to_str().unwrap().to_string()
    }
    async fn branch(&self, name: &str) -> br::CreateResult {
        br::create(&none(), None, &self.trunk_url(), "HEAD", &self.branch_url(name), &format!("创建分支 {name}"), false)
            .await
            .unwrap()
    }
}

/// r1: trunk/ (a.txt, b.txt), branches/, tags/; the working copy of trunk is `repo.trunk`.
fn standard() -> Repo {
    let fx = Fixture::new();
    let root = fx.checkout("root");
    let rp = Path::new(&root);
    for d in ["trunk", "branches", "tags"] {
        std::fs::create_dir(rp.join(d)).unwrap();
    }
    std::fs::write(rp.join("trunk/a.txt"), "a1\na2\na3\n").unwrap();
    std::fs::write(rp.join("trunk/b.txt"), "b1\n").unwrap();
    svn(&["add", "trunk", "branches", "tags"], rp);
    svn(&["commit", "-m", "布局"], rp);
    let repo = Repo { trunk: String::new(), fx };
    let trunk = repo.checkout(&repo.trunk_url(), "trunk");
    Repo { trunk, ..repo }
}

fn commit_in(wc: &str, message: &str) {
    svn(&["commit", "-m", message], Path::new(wc));
}

fn code_of(err: SvnError) -> CommandError {
    CommandError::from(err)
}

#[tokio::test]
async fn layout_is_inferred_for_trunk_branch_tag_and_other_paths() {
    if !tools_available() {
        return;
    }
    let repo = standard();
    let layout = br::repo_layout(&repo.trunk).await.unwrap();
    assert_eq!((layout.current.kind.as_str(), layout.current.name.as_str()), ("trunk", "trunk"));
    assert_eq!(layout.project_root.as_deref(), Some(repo.url()));
    assert_eq!(layout.branches_url, Some(format!("{}/branches", repo.url())));
    assert_eq!(layout.repo_root, repo.url());

    repo.branch("release-1").await;
    let wc = repo.checkout(&repo.branch_url("release-1"), "b1");
    let layout = br::repo_layout(&wc).await.unwrap();
    assert_eq!((layout.current.kind.as_str(), layout.current.name.as_str()), ("branch", "release-1"));
    assert_eq!(layout.project_root.as_deref(), Some(repo.url()));

    br::create(
        &none(),
        None,
        &repo.trunk_url(),
        "HEAD",
        &format!("{}/tags/v1", repo.url()),
        "创建标签 v1",
        false,
    )
    .await
    .unwrap();
    let tag = repo.checkout(&format!("{}/tags/v1", repo.url()), "t1");
    let layout = br::repo_layout(&tag).await.unwrap();
    assert_eq!((layout.current.kind.as_str(), layout.current.name.as_str()), ("tag", "v1"));

    // Not under trunk / branches / tags.
    let root = repo.checkout(repo.url(), "rootwc");
    svn(&["mkdir", "misc"], Path::new(&root));
    commit_in(&root, "创建 misc 目录");
    let misc = repo.checkout(&format!("{}/misc", repo.url()), "miscwc");
    let layout = br::repo_layout(&misc).await.unwrap();
    assert_eq!((layout.current.kind.as_str(), layout.current.name.as_str()), ("other", "misc"));
    assert!(layout.project_root.is_none() && layout.branches_url.is_none());
}

#[tokio::test]
async fn branches_lists_trunk_branches_tags_and_caches_until_refresh() {
    if !tools_available() {
        return;
    }
    let repo = standard();
    repo.branch("b-one").await;
    br::create(&none(), None, &repo.trunk_url(), "HEAD", &format!("{}/tags/v1", repo.url()), "tag", false)
        .await
        .unwrap();
    let all = br::branches(&repo.trunk, true, &none()).await.unwrap();
    assert!(all.has_trunk && all.has_branches_dir && all.has_tags_dir);
    let names: Vec<(&str, &str)> = all.items.iter().map(|i| (i.kind.as_str(), i.name.as_str())).collect();
    assert_eq!(names, vec![("trunk", "trunk"), ("branch", "b-one"), ("tag", "v1")]);
    assert!(all.items.iter().all(|i| i.rev > 0 && !i.author.is_empty() && !i.date.is_empty() && i.url.starts_with("file://")));

    // A branch created behind the cache's back shows up only with refresh.
    svn(&["copy", &repo.trunk_url(), &repo.branch_url("b-two"), "-m", "x"], &repo.fx.root);
    assert_eq!(br::branches(&repo.trunk, false, &none()).await.unwrap().items.len(), 3);
    assert_eq!(br::branches(&repo.trunk, true, &none()).await.unwrap().items.len(), 4);

    // The repository browser.
    let top = br::list(repo.url(), &none()).await.unwrap();
    assert_eq!(top.iter().map(|e| e.name.as_str()).collect::<Vec<_>>(), vec!["branches", "tags", "trunk"]);
    let files = br::list(&repo.trunk_url(), &none()).await.unwrap();
    assert!(files.iter().all(|e| e.kind == "file") && files.iter().any(|e| e.name == "a.txt" && e.size == Some(9)));
}

#[tokio::test]
async fn create_branch_tag_with_revision_and_the_refusals() {
    if !tools_available() {
        return;
    }
    let repo = standard();
    // r2 changes trunk; a branch from r1 does not have it.
    write(&repo.trunk, "b.txt", "b1\nb2\n");
    commit_in(&repo.trunk, "改 b");
    let old = br::create(&none(), None, &repo.trunk_url(), "1", &repo.branch_url("old"), "旧版", false).await.unwrap();
    assert!(old.revision >= 3);
    let new = br::create(&none(), None, &repo.trunk_url(), "HEAD", &repo.branch_url("new"), "新版", false).await.unwrap();
    assert!(new.revision > old.revision);
    let content = |name: &str| svn(&["cat", &format!("{}/b.txt", repo.branch_url(name))], &repo.fx.root);
    assert_eq!(content("old"), "b1\n");
    assert_eq!(content("new"), "b1\nb2\n");
    // Message and Chinese name arrive as written.
    let log = svn(&["log", "-r", &old.revision.to_string(), repo.url()], &repo.fx.root);
    assert!(log.contains("旧版"));
    br::create(&none(), None, &repo.trunk_url(), "HEAD", &format!("{}/tags/中文标签", repo.url()), "tag", false)
        .await
        .unwrap();

    // Same name again.
    let dup = br::create(&none(), None, &repo.trunk_url(), "HEAD", &repo.branch_url("new"), "x", false).await.unwrap_err();
    assert_eq!(code_of(dup).kind, ErrorKind::DuplicateName);
    // Bad names never reach the server.
    for bad in ["a b", "a:b", "x*", ""] {
        let to = format!("{}/branches/{}", repo.url(), bad.replace(' ', "%20"));
        let e = br::create(&none(), Some(bad), &repo.trunk_url(), "HEAD", &to, "x", false).await.unwrap_err();
        assert_eq!(code_of(e).kind, ErrorKind::InvalidName, "{bad}");
    }
    // The parent directory is missing: not_found, and nothing is created; with parents it is made.
    let to = format!("{}/releases/r1", repo.url());
    let missing = br::create(&none(), None, &repo.trunk_url(), "HEAD", &to, "x", false).await.unwrap_err();
    assert_eq!(code_of(missing).kind, ErrorKind::NotFound);
    br::create(&none(), None, &repo.trunk_url(), "HEAD", &to, "x", true).await.unwrap();
    // A source that does not exist is not_found too.
    let gone = br::create(&none(), None, &format!("{}/nope", repo.url()), "HEAD", &repo.branch_url("z"), "x", false)
        .await
        .unwrap_err();
    assert_eq!(code_of(gone).kind, ErrorKind::NotFound);
}

fn env(repo: &Repo) -> crate::snapshot::Env {
    repo.fx.env.clone()
}

#[tokio::test]
async fn switch_clean_with_changes_blocked_by_conflicts_and_undone() {
    if !tools_available() {
        return;
    }
    let repo = standard();
    repo.branch("b1").await;
    repo.checkout(&repo.branch_url("b1"), "bwc");
    let wc = repo.trunk.clone();
    svn(&["update"], Path::new(&wc));
    let rev = ops::info(&wc).await.unwrap().revision;

    // Clean switch: the snapshot only records where it came from.
    let (done, id) = branch_ops::switch(&env(&repo), &wc, &repo.branch_url("b1"), None, &none(), None, |_| {}, false)
        .await
        .unwrap();
    assert!(done.conflicts.is_empty());
    assert_eq!(ops::info(&wc).await.unwrap().url, repo.branch_url("b1"));
    let manifest = crate::snapshot::load(&repo.fx.env.config_dir, &wc, id.as_deref().unwrap()).unwrap().1;
    assert_eq!(manifest.kind, "switch");
    let info = manifest.switch.unwrap();
    assert_eq!((info.from_url.as_str(), info.from_rev), (repo.trunk_url().as_str(), rev));
    assert_eq!(info.local_changed, 0);

    // Undo without changes: back on trunk at the same revision.
    let undo = branch_ops::switch_undo(&env(&repo), &wc, id.as_deref().unwrap(), &HashMap::new(), &none(), None, |_| {})
        .await
        .unwrap();
    assert_eq!(ops::info(&wc).await.unwrap().url, repo.trunk_url());
    assert_eq!((undo.revision, undo.failed), (rev, 0));
    // The same snapshot cannot be undone twice.
    assert!(branch_ops::switch_undo(&env(&repo), &wc, id.as_deref().unwrap(), &HashMap::new(), &none(), None, |_| {})
        .await
        .is_err());

    // With local changes: stored, carried over, written back by the undo.
    write(&wc, "a.txt", "a1\nLOCAL\na3\n");
    write(&wc, "new.txt", "n\n");
    svn(&["add", "new.txt"], Path::new(&wc));
    let (_, id) = branch_ops::switch(&env(&repo), &wc, &repo.branch_url("b1"), None, &none(), None, |_| {}, false)
        .await
        .unwrap();
    let id = id.unwrap();
    assert_eq!(read(&wc, "a.txt"), "a1\nLOCAL\na3\n");
    let (_, m) = crate::snapshot::load(&repo.fx.env.config_dir, &wc, &id).unwrap();
    assert_eq!(m.switch.as_ref().unwrap().local_changed, 2);
    assert!(m.files.iter().any(|f| f.path == "a.txt") && m.files.iter().any(|f| f.path == "new.txt"));
    let summary = query::list(&repo.fx.env, &wc).into_iter().find(|s| s.id == id).unwrap();
    assert!(summary.undoable && summary.kind == "switch" && summary.switch.is_some());

    // A file edited after the switch stays as it is by default ...
    write(&wc, "a.txt", "a1\nAFTER\na3\n");
    let undo = branch_ops::switch_undo(&env(&repo), &wc, &id, &HashMap::new(), &none(), None, |_| {}).await.unwrap();
    assert_eq!(ops::info(&wc).await.unwrap().url, repo.trunk_url());
    assert_eq!(undo.kept, 1);
    assert_eq!(read(&wc, "a.txt"), "a1\nAFTER\na3\n");
    assert_eq!(read(&wc, "new.txt"), "n\n");
    assert!(undo.new_snapshot_id.is_none());

    // ... and is overwritten (current content stored first) when asked.
    let (_, id2) = branch_ops::switch(&env(&repo), &wc, &repo.branch_url("b1"), None, &none(), None, |_| {}, false)
        .await
        .unwrap();
    let id2 = id2.unwrap();
    write(&wc, "a.txt", "a1\nAGAIN\na3\n");
    let mut choices = HashMap::new();
    choices.insert("a.txt".to_string(), "overwrite".to_string());
    let undo = branch_ops::switch_undo(&env(&repo), &wc, &id2, &choices, &none(), None, |_| {}).await.unwrap();
    assert_eq!(read(&wc, "a.txt"), "a1\nAFTER\na3\n");
    assert!(undo.new_snapshot_id.is_some());

    // Conflicts block a switch before anything is touched.
    let other = repo.checkout(&repo.trunk_url(), "other");
    write(&other, "b.txt", "other\n");
    commit_in(&other, "other edit");
    write(&wc, "b.txt", "mine\n");
    svn(&["update"], Path::new(&wc));
    assert_eq!(ops::status(&wc).await.unwrap().iter().filter(|e| e.status_code == "conflicted").count(), 1);
    let before = std::fs::read_dir(repo.fx.env.config_dir.join("snapshots")).map(|d| d.count()).unwrap_or(0);
    let blocked = branch_ops::switch(&env(&repo), &wc, &repo.branch_url("b1"), None, &none(), None, |_| {}, false)
        .await
        .unwrap_err();
    assert_eq!(CommandError::from(blocked.error).kind, ErrorKind::HasConflicts);
    assert_eq!(ops::info(&wc).await.unwrap().url, repo.trunk_url());
    assert_eq!(before, std::fs::read_dir(repo.fx.env.config_dir.join("snapshots")).map(|d| d.count()).unwrap_or(0));
}

/// A branch `b1` with three commits: a.txt edited (r3), new.txt and dir/x.txt added (r4), b.txt
/// edited (r5). Returns the branch working copy.
async fn branch_with_work(repo: &Repo) -> String {
    repo.branch("b1").await;
    let b = repo.checkout(&repo.branch_url("b1"), "bwc");
    write(&b, "a.txt", "a1\nBRANCH\na3\n");
    commit_in(&b, "分支改 a");
    write(&b, "new.txt", "new\n");
    std::fs::create_dir(Path::new(&b).join("dir")).unwrap();
    write(&b, "dir/x.txt", "x\n");
    svn(&["add", "new.txt", "dir"], Path::new(&b));
    commit_in(&b, "分支新增文件");
    write(&b, "b.txt", "b1\nb-branch\n");
    commit_in(&b, "分支改 b\n第二行不进建议说明");
    svn(&["update"], Path::new(&repo.trunk));
    b
}

#[tokio::test]
async fn eligible_lists_unmerged_revisions_oldest_first_with_messages() {
    if !tools_available() {
        return;
    }
    let repo = standard();
    branch_with_work(&repo).await;
    let eligible = br::merge_eligible(&repo.trunk, &repo.branch_url("b1"), &none()).await.unwrap();
    let revs: Vec<u64> = eligible.iter().map(|e| e.revision).collect();
    assert_eq!(revs.len(), 3, "{revs:?}");
    assert!(revs.windows(2).all(|w| w[0] < w[1]));
    assert_eq!(eligible[0].message.trim(), "分支改 a");
    assert!(!eligible[0].author.is_empty() && !eligible[0].date.is_empty());

    let check = br::merge_precheck(&repo.trunk).await.unwrap();
    assert_eq!((check.local_changes, check.conflicts, check.mixed_revisions), (0, 0, false));
}

#[tokio::test]
async fn merge_all_then_undo_leaves_a_clean_working_copy() {
    if !tools_available() {
        return;
    }
    let repo = standard();
    branch_with_work(&repo).await;
    let wc = repo.trunk.clone();
    let url = repo.branch_url("b1");

    // Dry run first: lists the changes, touches nothing.
    let preview = br::merge_preview(&wc, &url, &[], &none()).await.unwrap();
    let paths: Vec<&str> = preview.files.iter().map(|f| f.path.as_str()).collect();
    for want in ["a.txt", "new.txt", "b.txt", "dir"] {
        assert!(paths.contains(&want), "{paths:?}");
    }
    assert!(preview.files.iter().all(|f| !f.conflict));
    assert!(ops::status(&wc).await.unwrap().is_empty());

    std::fs::write(Path::new(&wc).join("untracked-before.txt"), "u\n").unwrap();
    let mut lines = Vec::new();
    let done = branch_ops::merge(&env(&repo), &wc, &url, &[], &none(), None, |l| lines.push(l.to_string())).await.unwrap();
    assert!(lines.iter().any(|l| l.starts_with("A ") && l.contains("new.txt")), "{lines:?}");
    assert!(done.parsed.files.iter().any(|f| f.mergeinfo), "{:?}", done.parsed);
    assert!(done.parsed.files.iter().all(|f| !f.conflict));
    assert!(done.suggested_message.starts_with("合并 branches/b1 的 r"));
    assert!(done.suggested_message.contains("分支改 a") && !done.suggested_message.contains("第二行不进建议说明"));
    assert_eq!(read(&wc, "a.txt"), "a1\nBRANCH\na3\n");
    let id = done.snapshot_id.clone().unwrap();
    let (_, manifest) = crate::snapshot::load(&repo.fx.env.config_dir, &wc, &id).unwrap();
    assert_eq!(manifest.kind, "merge");
    assert!(manifest.files.is_empty());
    assert_eq!(manifest.merge.unwrap().status_before, vec!["untracked-before.txt".to_string()]);

    // The merge is a set of local changes, among them svn:mergeinfo on the root, which
    // `svn_diff` reports by property name.
    let status = ops::status(&wc).await.unwrap();
    let root = status.iter().find(|e| e.path == ".").unwrap();
    assert_eq!(root.prop_status, "modified");
    let diff = ops::diff(&wc, ".", None, false).await.unwrap();
    assert!(diff.props.iter().any(|p| p.name == "svn:mergeinfo"), "{:?}", diff.props);
    let a = ops::diff(&wc, "a.txt", None, false).await.unwrap();
    assert!(a.props.is_empty());

    // Merged revisions are not offered again.
    assert!(br::merge_eligible(&wc, &url, &none()).await.unwrap().is_empty());

    // A merge now would refuse: the working copy is not clean.
    let again = branch_ops::merge(&env(&repo), &wc, &url, &[], &none(), None, |_| {}).await.unwrap_err();
    assert_eq!(CommandError::from(again.error).kind, ErrorKind::NotClean);

    // Edit after the merge, then undo: everything goes, new files too, the user's own untracked
    // file stays, and the state before the undo is stored.
    write(&wc, "a.txt", "a1\nAFTER MERGE\na3\n");
    write(&wc, "new.txt", "edited after the merge\n");
    std::fs::write(Path::new(&wc).join("dir/extra.txt"), "never added\n").unwrap();
    let undo = branch_ops::merge_undo(&env(&repo), &wc, &id).await.unwrap();
    assert!(undo.clean && undo.failed.is_empty(), "{undo:?}");
    assert!(undo.removed.contains(&"dir".to_string()) || undo.removed.contains(&"new.txt".to_string()), "{undo:?}");
    assert!(undo.new_snapshot_id.is_some());
    assert_eq!(read(&wc, "a.txt"), "a1\na2\na3\n");
    assert!(!Path::new(&wc).join("new.txt").exists() && !Path::new(&wc).join("dir").exists());
    let status = ops::status(&wc).await.unwrap();
    assert_eq!(status.len(), 1, "{status:?}");
    assert_eq!(status[0].path, "untracked-before.txt");
    assert!(branch_ops::merge_undo(&env(&repo), &wc, &id).await.is_err());
}

#[tokio::test]
async fn cherry_pick_merges_only_the_chosen_revisions() {
    if !tools_available() {
        return;
    }
    let repo = standard();
    branch_with_work(&repo).await;
    let wc = repo.trunk.clone();
    let url = repo.branch_url("b1");
    let eligible = br::merge_eligible(&wc, &url, &none()).await.unwrap();
    let (first, last) = (eligible[0].revision, eligible[2].revision);
    let preview = br::merge_preview(&wc, &url, &[first, last], &none()).await.unwrap();
    assert!(preview.files.iter().any(|f| f.path == "a.txt") && !preview.files.iter().any(|f| f.path == "new.txt"));

    let done = branch_ops::merge(&env(&repo), &wc, &url, &[first, last], &none(), None, |_| {}).await.unwrap();
    assert_eq!(read(&wc, "a.txt"), "a1\nBRANCH\na3\n");
    assert_eq!(read(&wc, "b.txt"), "b1\nb-branch\n");
    assert!(!Path::new(&wc).join("new.txt").exists());
    assert!(done.suggested_message.starts_with(&format!("合并 branches/b1 的 r{first}、r{last}\n\n")));
    // The recorded mergeinfo lists exactly those revisions; the one in the middle stays eligible.
    let mergeinfo = svn(&["propget", "svn:mergeinfo", "."], Path::new(&wc));
    assert!(mergeinfo.contains(&format!("{first}")) && mergeinfo.contains(&format!("{last}")), "{mergeinfo}");
    let left = br::merge_eligible(&wc, &url, &none()).await.unwrap();
    assert_eq!(left.iter().map(|e| e.revision).collect::<Vec<_>>(), vec![eligible[1].revision]);
}

#[tokio::test]
async fn merge_is_refused_for_local_changes_and_mixed_revisions_and_reports_conflicts() {
    if !tools_available() {
        return;
    }
    let repo = standard();
    branch_with_work(&repo).await;
    let wc = repo.trunk.clone();
    let url = repo.branch_url("b1");

    // Untracked files do not count; a modified file does.
    std::fs::write(Path::new(&wc).join("untracked.txt"), "u\n").unwrap();
    assert_eq!(br::merge_precheck(&wc).await.unwrap().local_changes, 0);
    write(&wc, "b.txt", "local\n");
    let check = br::merge_precheck(&wc).await.unwrap();
    assert_eq!(check.local_changes, 1);
    let e = branch_ops::merge(&env(&repo), &wc, &url, &[], &none(), None, |_| {}).await.unwrap_err();
    assert_eq!(CommandError::from(e.error).kind, ErrorKind::NotClean);

    // Commit it: the committed file is now newer than the rest -> mixed revisions.
    write(&wc, "b.txt", "b1\nb-trunk\n");
    commit_in(&wc, "trunk 改 b");
    let check = br::merge_precheck(&wc).await.unwrap();
    assert!(check.mixed_revisions && check.max_rev > check.min_rev, "{check:?}");
    let e = branch_ops::merge(&env(&repo), &wc, &url, &[], &none(), None, |_| {}).await.unwrap_err();
    assert_eq!(CommandError::from(e.error).kind, ErrorKind::MixedRevisions);
    assert!(e.snapshot_id.is_none());
    svn(&["update"], Path::new(&wc));
    assert!(!br::merge_precheck(&wc).await.unwrap().mixed_revisions);

    // trunk and the branch both changed b.txt: the dry run says so, the merge conflicts and
    // reports the file; undo brings the working copy back.
    let preview = br::merge_preview(&wc, &url, &[], &none()).await.unwrap();
    assert!(preview.files.iter().any(|f| f.path == "b.txt" && f.conflict), "{preview:?}");
    let done = branch_ops::merge(&env(&repo), &wc, &url, &[], &none(), None, |_| {}).await.unwrap();
    assert!(done.parsed.files.iter().any(|f| f.path == "b.txt" && f.conflict));
    assert!(ops::status(&wc).await.unwrap().iter().any(|e| e.status_code == "conflicted" && e.path == "b.txt"));
    let undo = branch_ops::merge_undo(&env(&repo), &wc, done.snapshot_id.as_deref().unwrap()).await.unwrap();
    assert!(undo.clean);
    assert_eq!(read(&wc, "b.txt"), "b1\nb-trunk\n");
    let left: Vec<String> = ops::status(&wc).await.unwrap().into_iter().map(|e| e.path).collect();
    assert_eq!(left, vec!["untracked.txt".to_string()]);
}

fn hook_tool(name: &str) -> Option<String> {
    let out = Command::new("which").arg(name).output().ok()?;
    out.status.success().then(|| String::from_utf8_lossy(&out.stdout).trim().to_string())
}

#[tokio::test]
async fn a_pre_commit_hook_refusing_mergeinfo_is_recognised() {
    if !tools_available() {
        return;
    }
    let Some(svnlook) = hook_tool("svnlook") else {
        eprintln!("skipping: svnlook not available");
        return;
    };
    let repo = standard();
    branch_with_work(&repo).await;
    let hook = repo.fx.root.join("repo/hooks/pre-commit");
    std::fs::write(
        &hook,
        format!(
            "#!/bin/sh\nif {svnlook} changed -t \"$2\" \"$1\" | grep -q '^_U'; then\n  echo \"合并提交需要管理员处理\" >&2\n  echo \"请联系仓库管理员\" >&2\n  exit 1\nfi\nexit 0\n"
        ),
    )
    .unwrap();
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&hook, std::fs::Permissions::from_mode(0o755)).unwrap();
    }
    let wc = repo.trunk.clone();
    let url = repo.branch_url("b1");
    // Plain edits go through the hook.
    write(&wc, "c.txt", "plain\n");
    svn(&["add", "c.txt"], Path::new(&wc));
    ops::commit(&wc, &["c.txt".to_string()], "普通提交", &none(), |_| {}).await.unwrap();
    svn(&["update"], Path::new(&wc));

    let done = branch_ops::merge(&env(&repo), &wc, &url, &[], &none(), None, |_| {}).await.unwrap();
    assert!(done.parsed.files.iter().any(|f| f.mergeinfo));
    let files: Vec<String> = ops::status(&wc).await.unwrap().into_iter().filter(|e| e.status_code != "unversioned").map(|e| e.path).collect();
    let err = ops::commit(&wc, &files, &done.suggested_message, &none(), |_| {}).await.unwrap_err();
    let error = CommandError::from(err);
    assert_eq!(error.kind, ErrorKind::HookRejected, "{error:?}");
    assert_eq!(error.code.as_deref(), Some("E165001"));
    assert_eq!(error.hook_output.as_deref().map(String::as_str), Some("合并提交需要管理员处理\n请联系仓库管理员"));
    // The merge result is still there to undo.
    assert!(ops::status(&wc).await.unwrap().iter().any(|e| e.path == "new.txt"));
}

fn free_port() -> u16 {
    std::net::TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap().port()
}

struct Server(std::process::Child);
impl Drop for Server {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

#[tokio::test]
async fn svnserve_authz_refusal_is_recognised() {
    if !tools_available() {
        return;
    }
    let Some(svnserve) = hook_tool("svnserve") else {
        eprintln!("skipping: svnserve not available");
        return;
    };
    let repo = standard();
    let conf = repo.fx.root.join("repo/conf");
    std::fs::write(
        conf.join("svnserve.conf"),
        "[general]\nanon-access = none\nauth-access = write\npassword-db = passwd\nauthz-db = authz\n",
    )
    .unwrap();
    std::fs::write(conf.join("passwd"), "[users]\ntester = secret\n").unwrap();
    std::fs::write(conf.join("authz"), "[/]\ntester = r\n[/branches]\ntester = rw\n").unwrap();
    let port = free_port();
    let child = Command::new(&svnserve)
        .args(["-d", "--foreground", "--listen-host", "127.0.0.1", "--listen-port", &port.to_string(), "-r"])
        .arg(repo.fx.root.to_str().unwrap())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .spawn();
    let Ok(child) = child else {
        eprintln!("skipping: svnserve could not start");
        return;
    };
    let _server = Server(child);
    let remote = format!("svn://127.0.0.1:{port}/repo/trunk");
    let creds = Credentials { username: "tester".into(), password: "secret".into(), remember: false };
    let session = NetSession::from_credentials(Some(&creds));
    let mut up = false;
    for _ in 0..50 {
        let args = session.build(&["info", "--xml"], &[remote.as_str()]);
        if session.run(&args, None).await.is_ok() {
            up = true;
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(100)).await;
    }
    if !up {
        eprintln!("skipping: svnserve did not answer");
        return;
    }
    let wc = repo.fx.root.join("remote");
    let args = session.build(&["checkout"], &[remote.as_str(), wc.to_str().unwrap()]);
    session.run(&args, None).await.unwrap();
    let wc = wc.to_str().unwrap().to_string();
    write(&wc, "a.txt", "denied\n");
    let err = ops::commit(&wc, &["a.txt".to_string()], "不该成功", &session, |_| {}).await.unwrap_err();
    let error = CommandError::from(err);
    assert_eq!(error.kind, ErrorKind::AuthzDenied, "{error:?}");
    assert!(error.hook_output.is_none());
}

#[test]
fn authz_and_hook_codes_map_to_kinds() {
    let kind = |text: &str| CommandError::from(SvnError::CommandFailed(text.into()));
    let e = kind("svn: E170013: Commit failed (details follow):\nsvn: E220004: Access denied\n");
    assert_eq!(e.kind, ErrorKind::AuthzDenied);
    assert_eq!(e.code.as_deref(), Some("E220004"));
    let http = kind("svn: E175013: Access to '/svn/r/!svn/txr/12-a/trunk/a.txt' forbidden\n");
    assert_eq!(http.kind, ErrorKind::Other);
    let http403 = kind("svn: E170013: Unable to connect\nsvn: E175013: Server sent unexpected return value (403 Forbidden) in response to MKACTIVITY request\n");
    assert_eq!(http403.kind, ErrorKind::AuthzDenied);
    let http403b = kind("svn: E195023: Changing file '/x' is forbidden by the server\nsvn: E175013: Access to '/x' forbidden (403)\n");
    assert_eq!(http403b.kind, ErrorKind::AuthzDenied);
    let hook = kind("svn: E165001: Commit failed (details follow):\nsvn: E165001: Commit blocked by pre-commit hook (exit code 1) with output:\n第一行\n  第二行\n");
    assert_eq!(hook.kind, ErrorKind::HookRejected);
    assert_eq!(hook.hook_output.as_deref().map(String::as_str), Some("第一行\n  第二行"));
    let json = serde_json::to_value(&hook).unwrap();
    assert_eq!(json["kind"], "hook_rejected");
    assert_eq!(json["hook_output"], "第一行\n  第二行");
    // Other errors carry no hook output and no snapshot id.
    let plain = serde_json::to_value(kind("svn: E160028: out of date\n")).unwrap();
    assert!(plain.get("hook_output").is_none() && plain.get("snapshot_id").is_none());
}

#[tokio::test]
async fn head_revision_revision_check_and_history_of_another_branch() {
    if !tools_available() {
        return;
    }
    let repo = standard();
    branch_with_work(&repo).await;
    // HEAD is the repository's latest revision, past the last change of trunk.
    let all = br::branches(&repo.trunk, true, &none()).await.unwrap();
    let trunk_rev = all.items.iter().find(|i| i.kind == "trunk").unwrap().rev;
    let head = all.head.expect("head");
    assert!(head > trunk_rev, "head {head} trunk {trunk_rev}");
    assert_eq!(all.items.iter().map(|i| i.rev).max(), Some(head));
    // The cached list still reports a fresh HEAD.
    svn(&["copy", &repo.trunk_url(), &repo.branch_url("b-late"), "-m", "x"], &repo.fx.root);
    assert_eq!(br::branches(&repo.trunk, false, &none()).await.unwrap().head, Some(head + 1));

    // "指定版本" check: a revision beyond HEAD, does not exist (svn follows a branch back through its copy, as switch does).
    assert!(br::rev_exists(&repo.branch_url("b1"), head, &none()).await.unwrap());
    assert!(!br::rev_exists(&repo.branch_url("b1"), head + 50, &none()).await.unwrap());
    assert!(!br::rev_exists(&repo.branch_url("b1"), 0, &none()).await.unwrap());

    // Files and diff of a revision of another branch, read by URL.
    let base = repo.branch_url("b1");
    let eligible = br::merge_eligible(&repo.trunk, &base, &none()).await.unwrap();
    let first = eligible[0].revision;
    let files = ops::revision_files_in(&repo.trunk, first, Some(&base), &none()).await.unwrap();
    assert_eq!(files.iter().map(|f| f.path.as_str()).collect::<Vec<_>>(), vec!["a.txt"]);
    let diff = ops::diff_at_url(&repo.trunk, &base, "a.txt", first, &none()).await.unwrap();
    assert_eq!((diff.added, diff.removed), (1, 1));
    assert!(diff.hunks[0].lines.iter().any(|l| l.text == "BRANCH"));
    // From the working copy's own side the same revision lists the path under the branch.
    let own = ops::revision_files(&repo.trunk, first, &none()).await.unwrap();
    assert_eq!(own[0].path, "/branches/b1/a.txt");
}
