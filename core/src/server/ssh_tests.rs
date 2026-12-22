// Tests of remote (SSH) nodes against a real sshd: started as the current user, on a random
// port, with its own host key and authorized key, so no root and nothing of the real ~/.ssh is
// touched. The "remote" machine is this machine, with a temporary directory as its root.
// When sshd or ssh-keygen cannot be started the tests print why and pass without running.

use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicU32, Ordering};
use std::time::{Duration, Instant};

use serde_json::{json, Value};

use super::authz::{self, ProtectParams, SaveOptions};
use super::backup;
use super::config::{self, SshDraft};
use super::env::test_support::free_port;
use super::env::{file_url, Env};
use super::hooks::{self, HookConfig};
use super::node::LocalNode;
use super::remote::{self, RootSearch};
use super::repos;
use super::ssh::{self, sh_quote, MemoryStore};
use super::svnserve::Manager;
use super::users;
use crate::rpc::Ctx;
use crate::svn::error::{ErrorKind, Fingerprint};

/// Search nothing: for probes whose root is given or that must not find some other server's.
const NONE: RootSearch = RootSearch { running_server: false, places: &[] };

const PASS: &str = "S3cr3t-Passphrase-QQ";
const WRONG: &str = "Wr0ng-Passphrase-QQ";
const PASSWORD: &str = "Pw-never-stored-9981";
const ADMIN_PW: &str = "Adm1n-pass-77";
const DEV_PW: &str = "D3v-pass-4242";

static START_COUNTER: AtomicU32 = AtomicU32::new(0);

/// A throw-away sshd.
struct Sshd {
    dir: tempfile::TempDir,
    port: u16,
    child: Option<Child>,
    user: String,
    log: PathBuf,
}

fn run_ok(program: &str, args: &[&str]) -> Result<String, String> {
    let out = Command::new(program).args(args).stdin(Stdio::null()).output().map_err(|e| format!("{program}: {e}"))?;
    if out.status.success() {
        Ok(String::from_utf8_lossy(&out.stdout).trim().to_string())
    } else {
        Err(format!("{program} failed: {}", String::from_utf8_lossy(&out.stderr)))
    }
}

impl Sshd {
    fn host_key(&self) -> PathBuf {
        self.dir.path().join("host_key")
    }

    fn client_key(&self) -> PathBuf {
        self.dir.path().join("client_key")
    }

    /// `None` (with the reason printed) when this machine cannot run the test sshd.
    fn start() -> Option<Sshd> {
        match Sshd::try_start() {
            Ok(s) => Some(s),
            Err(why) => {
                eprintln!("SKIPPED (no usable sshd): {why}");
                None
            }
        }
    }

    fn try_start() -> Result<Sshd, String> {
        if !Path::new("/usr/sbin/sshd").exists() {
            return Err("/usr/sbin/sshd does not exist".into());
        }
        let dir = tempfile::tempdir().map_err(|e| e.to_string())?;
        let p = dir.path();
        let user = run_ok("id", &["-un"])?;
        run_ok("ssh-keygen", &["-q", "-t", "ed25519", "-N", "", "-f", &p.join("host_key").to_string_lossy()])?;
        run_ok("ssh-keygen", &["-q", "-t", "ed25519", "-N", PASS, "-f", &p.join("client_key").to_string_lossy()])?;
        std::fs::copy(p.join("client_key.pub"), p.join("authorized_keys")).map_err(|e| e.to_string())?;
        let mut sshd = Sshd { dir, port: free_port(), child: None, user, log: PathBuf::new() };
        sshd.launch()?;
        Ok(sshd)
    }

    fn launch(&mut self) -> Result<(), String> {
        let p = self.dir.path();
        let n = START_COUNTER.fetch_add(1, Ordering::SeqCst);
        self.log = p.join(format!("sshd-{n}.log"));
        let config = format!(
            "Port {port}\nListenAddress 127.0.0.1\nHostKey {host}\nAuthorizedKeysFile {auth}\nPidFile {pid}\nStrictModes no\nUsePAM no\n\
             PasswordAuthentication no\nKbdInteractiveAuthentication no\nPubkeyAuthentication yes\nLogLevel DEBUG1\n",
            port = self.port,
            host = self.host_key().display(),
            auth = p.join("authorized_keys").display(),
            pid = p.join(format!("sshd-{n}.pid")).display(),
        );
        let config_path = p.join(format!("sshd_config-{n}"));
        std::fs::write(&config_path, config).map_err(|e| e.to_string())?;
        let log = std::fs::File::create(&self.log).map_err(|e| e.to_string())?;
        let child = Command::new("/usr/sbin/sshd")
            .args(["-D", "-e", "-f"])
            .arg(&config_path)
            .args(["-p", &self.port.to_string()])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(log)
            .spawn()
            .map_err(|e| format!("cannot run sshd: {e}"))?;
        self.child = Some(child);
        let started = Instant::now();
        loop {
            if let Some(Ok(Some(status))) = self.child.as_mut().map(|c| c.try_wait()) {
                let text = std::fs::read_to_string(&self.log).unwrap_or_default();
                self.child = None;
                return Err(format!("sshd exited ({status}): {}", text.trim()));
            }
            if std::net::TcpStream::connect(("127.0.0.1", self.port)).is_ok() {
                return Ok(());
            }
            if started.elapsed() > Duration::from_secs(8) {
                self.stop();
                return Err("sshd did not listen in time".into());
            }
            std::thread::sleep(Duration::from_millis(50));
        }
    }

    fn stop(&mut self) {
        if let Some(mut child) = self.child.take() {
            // The per-connection processes are children of the listener: end them first.
            let _ = Command::new("pkill").args(["-P", &child.id().to_string()]).stdin(Stdio::null()).output();
            let _ = child.kill();
            let _ = child.wait();
        }
    }

    /// Stop sshd and start it again on the same port with a different host key.
    fn restart_with_new_host_key(&mut self) {
        self.stop();
        std::fs::remove_file(self.host_key()).unwrap();
        std::fs::remove_file(self.dir.path().join("host_key.pub")).unwrap();
        run_ok("ssh-keygen", &["-q", "-t", "ed25519", "-N", "", "-f", &self.host_key().to_string_lossy()]).unwrap();
        self.launch().unwrap();
    }

    fn restart(&mut self) {
        self.stop();
        self.launch().unwrap();
    }

    fn log_text(&self) -> String {
        std::fs::read_to_string(&self.log).unwrap_or_default()
    }

    fn draft(&self, root: Option<&Path>) -> SshDraft {
        SshDraft {
            name: "测试服务器".into(),
            host: "127.0.0.1".into(),
            ssh_port: Some(self.port),
            user: self.user.clone(),
            auth: Some("key".into()),
            key_path: Some(self.client_key().to_string_lossy().into_owned()),
            secret: Some(PASS.into()),
            root: root.map(|r| r.to_string_lossy().into_owned()),
        }
    }

    /// The SHA256 the way `ssh-keygen -l` prints it for the host key.
    fn host_fingerprint_text(&self) -> String {
        run_ok("ssh-keygen", &["-l", "-E", "sha256", "-f", &self.dir.path().join("host_key.pub").to_string_lossy()]).unwrap()
    }
}

impl Drop for Sshd {
    fn drop(&mut self) {
        self.stop();
    }
}

fn trust(config_dir: &Path, sshd: &Sshd, fp: &Fingerprint) {
    ssh::trust_host(config_dir, "127.0.0.1", sshd.port, fp).unwrap();
}

/// A remote node whose root is `root`, saved and trusted; the environment to work in.
struct Remote {
    sshd: Sshd,
    work: tempfile::TempDir,
    config_dir: PathBuf,
    root: PathBuf,
    env: Env,
}

fn remote() -> Option<Remote> {
    let sshd = Sshd::start()?;
    let work = tempfile::tempdir().unwrap();
    let config_dir = work.path().join("config");
    let root = work.path().join("srv-root");
    std::fs::create_dir_all(&root).unwrap();
    let draft = sshd.draft(Some(&root));
    let first = remote::add_node(&config_dir, &draft, &NONE).unwrap();
    assert!(!first.saved);
    trust(&config_dir, &sshd, first.probe.fingerprint.as_ref().unwrap());
    let added = remote::add_node(&config_dir, &draft, &NONE).unwrap();
    assert!(added.saved, "{:?}", added.probe);
    let id = added.node.unwrap().id;
    let env = super::api::build_env(&config_dir, &id).unwrap();
    Some(Remote { sshd, work, config_dir, root, env })
}

fn local_tool(name: &str) -> String {
    super::tools::find(&LocalNode::new(), name, false).unwrap_or_else(|| panic!("{name} is needed")).path
}

/// Run an svn tool on this machine (what a client would do against the remote repository).
fn svnmucc(args: &[&str]) {
    let out = Command::new(local_tool("svnmucc")).env("LC_ALL", "en_US.UTF-8").arg("--non-interactive").args(args).output().unwrap();
    assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
}

fn all_text_under(dir: &Path) -> String {
    let mut text = String::new();
    if let Ok(entries) = std::fs::read_dir(dir) {
        for e in entries.flatten() {
            let p = e.path();
            if p.is_dir() {
                text.push_str(&all_text_under(&p));
            } else {
                text.push_str(&String::from_utf8_lossy(&std::fs::read(&p).unwrap_or_default()));
            }
        }
    }
    text
}

// ------------------------------------------------------------------ quoting

#[test]
fn sh_quote_survives_a_real_shell() {
    assert_eq!(sh_quote("plain"), "'plain'");
    assert_eq!(sh_quote("a b"), "'a b'");
    assert_eq!(sh_quote("it's"), "'it'\\''s'");
    assert_eq!(sh_quote(""), "''");
    for text in [
        "a b",
        "it's",
        "$HOME",
        "`touch /tmp/pwned`",
        "$(id)",
        "a;b&&c|d>e<f",
        "x\\y",
        "\"double\"",
        "new\nline",
        "中文 路径",
        "'",
        "''",
        "~",
        "*",
        "-rf",
    ] {
        let out = Command::new("/bin/sh").arg("-c").arg(format!("printf %s {}", sh_quote(text))).output().unwrap();
        assert_eq!(String::from_utf8_lossy(&out.stdout), text, "{text:?}");
    }
    // What is shown to the user is quoted only when needed.
    assert_eq!(ssh::sh_arg("/srv/svn"), "/srv/svn");
    assert_eq!(ssh::sh_arg("/srv/my svn"), "'/srv/my svn'");
    assert_eq!(ssh::rp(Path::new("/srv/svn")), "/srv/svn");
}

// ------------------------------------------------------------------ connect, trust, probe

#[test]
fn probe_asks_for_trust_then_passes_all_four_steps_and_finds_the_root() {
    let Some(sshd) = Sshd::start() else { return };
    let work = tempfile::tempdir().unwrap();
    let config_dir = work.path().join("config");
    // A root with a real repository inside, found by looking in a list of places (injected).
    let root = work.path().join("candidate-root");
    let local = super::env::test_support::env_in(work.path(), free_port());
    std::fs::create_dir_all(&root).unwrap();
    let mut cfg = local.cfg.clone();
    cfg.root = root.to_string_lossy().into_owned();
    let local = Env::new(local.node.clone(), cfg);
    repos::create(&local, "proj", false).unwrap();
    let empty = work.path().join("empty-root");
    std::fs::create_dir_all(&empty).unwrap();
    let nowhere = work.path().join("nowhere");
    let places = [nowhere.to_str().unwrap(), empty.to_str().unwrap(), root.to_str().unwrap()];
    let candidates = RootSearch { running_server: false, places: &places };

    // First time: the host key is unknown, nothing else is tried.
    let draft = sshd.draft(None);
    let first = remote::probe_draft(&config_dir, &draft, &candidates).unwrap();
    assert_eq!(first.steps.len(), 1);
    assert_eq!(first.steps[0].key, "connect");
    assert!(!first.steps[0].ok);
    assert_eq!(first.steps[0].kind.as_deref(), Some("ssh_host_unknown"));
    let fp = first.fingerprint.clone().expect("fingerprint");
    assert_eq!(fp.algo, "ED25519");
    assert!(sshd.host_fingerprint_text().contains(&format!("SHA256:{}", fp.sha256)), "{fp:?} vs {}", sshd.host_fingerprint_text());
    assert!(!sshd.log_text().contains("userauth-request"), "no login was tried");

    // Trusted: connect, auth, tools and root all pass; the root is found among the candidates.
    trust(&config_dir, &sshd, &fp);
    let ok = remote::probe_draft(&config_dir, &draft, &candidates).unwrap();
    assert!(ok.all_ok(), "{ok:?}");
    assert_eq!(ok.steps.iter().map(|s| s.key).collect::<Vec<_>>(), ["connect", "auth", "tools", "root"]);
    assert_eq!(ok.root_found.as_deref(), root.to_str());
    assert!(ok.os.is_some());
    assert!(ok.steps[2].output.as_deref().unwrap_or("").contains("svnadmin"));
    assert_eq!(ok.fingerprint.as_ref(), Some(&fp));
    // The trusted list is OpenSvn's own file.
    let known = std::fs::read_to_string(config_dir.join(ssh::KNOWN_HOSTS_FILE)).unwrap();
    assert!(known.contains(&fp.sha256));

    // A root the user typed is only checked for existing and being readable.
    let typed = remote::probe_draft(&config_dir, &sshd.draft(Some(&empty)), &NONE).unwrap();
    assert!(typed.all_ok(), "{typed:?}");
    assert_eq!(typed.root_found.as_deref(), empty.to_str());
    let bad = remote::probe_draft(&config_dir, &sshd.draft(Some(&nowhere)), &NONE).unwrap();
    assert!(!bad.all_ok());
    assert_eq!(bad.steps.last().unwrap().key, "root");
    // Nothing found anywhere: the root step fails with a hint to type it.
    let poor = [nowhere.to_str().unwrap(), empty.to_str().unwrap()];
    let lost = remote::probe_draft(&config_dir, &sshd.draft(None), &RootSearch { running_server: false, places: &poor }).unwrap();
    assert!(!lost.steps[3].ok);
    assert!(lost.steps[3].message.as_deref().unwrap().contains("手动填写"));

    // Nothing is saved by a probe; adding saves it only when everything passed.
    assert!(!config_dir.join(config::NODES_FILE).exists());
    let added = remote::add_node(&config_dir, &draft, &candidates).unwrap();
    assert!(added.saved);
    let node = added.node.unwrap();
    assert!(node.id.starts_with("ssh-"));
    assert_eq!(node.kind, "ssh");
    assert_eq!(node.root, root.to_str().unwrap());
    assert_eq!(node.backup_dir, config::default_remote_backup_dir(&node.root));
    assert!(node.backup_dir.ends_with("/svn-backups"));
    assert_eq!(node.ssh_port, sshd.port);
    assert_eq!(config::load(&config_dir).len(), 2);
    let unsaved = remote::add_node(&config_dir, &sshd.draft(Some(&nowhere)), &NONE).unwrap();
    assert!(!unsaved.saved && unsaved.node.is_none());
    assert_eq!(config::load(&config_dir).len(), 2);
}

#[test]
fn a_server_process_with_dash_r_reveals_the_root() {
    let Some(r) = remote() else { return };
    let repo_root = r.work.path().join("served");
    std::fs::create_dir_all(&repo_root).unwrap();
    let mut cfg = r.env.cfg.clone();
    cfg.root = repo_root.to_string_lossy().into_owned();
    let served = Env::new(r.env.node.clone(), cfg);
    repos::create(&served, "proj", false).unwrap();
    let port = free_port().to_string();
    let mut svnserve = Command::new(local_tool("svnserve"))
        .args(["-d", "--foreground", "-r", &repo_root.to_string_lossy(), "--listen-port", &port, "--listen-host", "127.0.0.1"])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .unwrap();
    std::thread::sleep(Duration::from_millis(500));
    let found = remote::discover_root(r.env.node.as_ref(), &RootSearch { running_server: true, places: &[] });
    // Not covered by -r: not the one, so the status of an unrelated repository is unaffected.
    let other = r.work.path().join("other-repo");
    let covers = remote::svnserve_serves(&r.env, &repo_root.join("proj"));
    let outside = remote::svnserve_serves(&r.env, &other.join("x"));
    let status = remote::status(&r.env);
    let _ = svnserve.kill();
    let _ = svnserve.wait();
    assert_eq!(found.as_deref(), repo_root.to_str(), "the root comes from svnserve's -r");
    assert!(covers);
    assert!(!outside);
    assert_eq!(status.state, "running");
    assert_eq!(status.manager.as_deref(), Some("process"));
    assert!(status.pid.is_some());
    assert!(status.remote);
    assert_eq!(status.ssh.as_deref(), Some(format!("{}@127.0.0.1:{}", r.sshd.user, r.sshd.port).as_str()));
    assert!(status.fingerprint.is_some());
    assert_eq!(status.local_url, "svn://127.0.0.1");
    assert!(status.lan_urls.is_empty());
}

#[test]
fn a_changed_host_key_stops_before_any_login() {
    let Some(mut sshd) = Sshd::start() else { return };
    let work = tempfile::tempdir().unwrap();
    let config_dir = work.path().join("config");
    let draft = sshd.draft(Some(work.path()));
    let first = remote::probe_draft(&config_dir, &draft, &NONE).unwrap();
    let old = first.fingerprint.unwrap();
    trust(&config_dir, &sshd, &old);
    assert!(remote::probe_draft(&config_dir, &draft, &NONE).unwrap().all_ok());
    let added = remote::add_node(&config_dir, &draft, &NONE).unwrap();
    let id = added.node.unwrap().id;

    sshd.restart_with_new_host_key();
    let probe = remote::probe_draft(&config_dir, &draft, &NONE).unwrap();
    assert_eq!(probe.steps.len(), 1, "stops at the first step");
    assert_eq!(probe.steps[0].kind.as_deref(), Some("ssh_host_changed"));
    let new = probe.fingerprint.clone().unwrap();
    assert_ne!(new, old);
    assert_eq!(probe.old_fingerprint.as_ref(), Some(&old));
    assert!(!sshd.log_text().contains("userauth-request"), "authentication must not be tried:\n{}", sshd.log_text());

    // A saved node refuses too, with both fingerprints in the error.
    let err = super::api::build_env(&config_dir, &id).err().expect("refused");
    assert_eq!(err.kind, ErrorKind::SshHostChanged);
    let json = serde_json::to_value(&err).unwrap();
    assert_eq!(json["kind"], "ssh_host_changed");
    assert_eq!(json["fingerprint"]["sha256"], new.sha256);
    assert_eq!(json["old_fingerprint"]["sha256"], old.sha256);
    assert!(!sshd.log_text().contains("userauth-request"));

    // After the user trusts the new key it works again.
    trust(&config_dir, &sshd, &new);
    assert!(super::api::build_env(&config_dir, &id).is_ok());
}

#[test]
fn wrong_secrets_and_dead_ports_have_their_own_errors_and_leak_nothing() {
    let Some(sshd) = Sshd::start() else { return };
    let work = tempfile::tempdir().unwrap();
    let config_dir = work.path().join("config");
    let first = remote::probe_draft(&config_dir, &sshd.draft(None), &NONE).unwrap();
    trust(&config_dir, &sshd, first.fingerprint.as_ref().unwrap());

    // A wrong key passphrase.
    let mut draft = sshd.draft(Some(work.path()));
    draft.secret = Some(WRONG.into());
    let probe = remote::probe_draft(&config_dir, &draft, &NONE).unwrap();
    assert_eq!(probe.steps.len(), 2);
    assert!(probe.steps[0].ok && !probe.steps[1].ok);
    assert_eq!(probe.steps[1].kind.as_deref(), Some("ssh_auth_failed"));
    // No passphrase for an encrypted key.
    draft.secret = None;
    let probe = remote::probe_draft(&config_dir, &draft, &NONE).unwrap();
    assert_eq!(probe.steps[1].kind.as_deref(), Some("ssh_auth_failed"));
    // Password login against a server that has it switched off.
    draft.auth = Some("password".into());
    draft.secret = Some(PASSWORD.into());
    let probe = remote::probe_draft(&config_dir, &draft, &NONE).unwrap();
    assert_eq!(probe.steps[1].kind.as_deref(), Some("ssh_auth_failed"));
    // A key file that is not there.
    let mut missing = sshd.draft(Some(work.path()));
    missing.key_path = Some(work.path().join("no-such-key").to_string_lossy().into_owned());
    let probe = remote::probe_draft(&config_dir, &missing, &NONE).unwrap();
    assert_eq!(probe.steps[1].kind.as_deref(), Some("ssh_auth_failed"));

    // Nothing listens: unreachable, with the reason.
    let mut dead = sshd.draft(Some(work.path()));
    dead.ssh_port = Some(free_port());
    let started = Instant::now();
    let probe = remote::probe_draft(&config_dir, &dead, &NONE).unwrap();
    assert_eq!(probe.steps.len(), 1);
    assert_eq!(probe.steps[0].kind.as_deref(), Some("ssh_unreachable"));
    assert!(probe.steps[0].message.as_deref().unwrap().starts_with("连不上服务器："));
    assert!(started.elapsed() < Duration::from_secs(12));

    // Everything above, as text: neither passphrase nor the password appears.
    let text = format!("{probe:?}{}", serde_json::to_string(&probe).unwrap());
    for secret in [PASS, WRONG, PASSWORD] {
        assert!(!text.contains(secret));
    }
    // The same errors from a saved node (the secret in the keychain is wrong).
    let ok = remote::add_node(&config_dir, &sshd.draft(Some(work.path())), &NONE).unwrap();
    let id = ok.node.unwrap().id;
    remote::set_node(&config_dir, &id, &config::NodePatch::default(), Some(WRONG)).unwrap();
    let err = super::api::build_env(&config_dir, &id).err().expect("auth fails");
    assert_eq!(err.kind, ErrorKind::SshAuthFailed);
    let shown = format!("{err:?}{}", serde_json::to_string(&err).unwrap());
    for secret in [PASS, WRONG, PASSWORD] {
        assert!(!shown.contains(secret));
    }
    // Back to the right passphrase: the open connection was dropped and the next call logs in again.
    remote::set_node(&config_dir, &id, &config::NodePatch::default(), Some(PASS)).unwrap();
    assert!(super::api::build_env(&config_dir, &id).is_ok());
}

#[test]
fn secrets_stay_out_of_files_and_replies() {
    let Some(r) = remote() else { return };
    let id = r.env.cfg.id.clone();
    // The keychain (memory here) has the passphrase; the config directory has no trace of it.
    assert_eq!(ssh::secret_store().get(&id).as_deref(), Some(PASS));
    assert!(!all_text_under(&r.config_dir).contains(PASS));
    let nodes = serde_json::to_string(&config::load(&r.config_dir)).unwrap();
    assert!(!nodes.contains(PASS) && nodes.contains(&id));
    // A new secret goes to the keychain only; clearing removes it.
    remote::set_node(&r.config_dir, &id, &config::NodePatch { name: Some("改名".into()), ..Default::default() }, Some(WRONG)).unwrap();
    assert_eq!(ssh::secret_store().get(&id).as_deref(), Some(WRONG));
    assert!(!all_text_under(&r.config_dir).contains(WRONG));
    remote::set_node(&r.config_dir, &id, &config::NodePatch::default(), Some("")).unwrap();
    assert_eq!(ssh::secret_store().get(&id), None);
    assert_eq!(config::get(&r.config_dir, &id).unwrap().name, "改名");
    remote::set_node(&r.config_dir, &id, &config::NodePatch::default(), Some(PASS)).unwrap();
    // Failed file operations name the path, never a secret.
    let err = r.env.node.read(&r.work.path().join("not-here")).unwrap_err();
    assert!(!format!("{err:?}").contains(PASS));
    // Removing the node removes the keychain entry and the record, not the server's files.
    remote::remove_node(&r.config_dir, &id).unwrap();
    assert_eq!(ssh::secret_store().get(&id), None);
    assert_eq!(config::load(&r.config_dir).len(), 1);
    assert!(r.root.exists());
    assert!(remote::remove_node(&r.config_dir, "local").is_err());
    assert!(!ssh::is_connected(&id));
}

// ------------------------------------------------------------------ the pool

#[test]
fn connections_are_pooled_closed_when_idle_and_reopened() {
    let Some(mut r) = remote() else { return };
    let id = r.env.cfg.id.clone();
    assert!(ssh::is_connected(&id));
    assert!(r.env.node.is_dir(&r.root));
    // Idle connections are closed; the next call opens a new one.
    ssh::block(ssh::reap_idle_node(&id, Duration::from_secs(3600)));
    assert!(ssh::is_connected(&id), "not idle long enough");
    ssh::block(ssh::reap_idle_node(&id, Duration::ZERO));
    assert!(!ssh::is_connected(&id));
    assert!(r.env.node.is_dir(&r.root));
    assert!(ssh::is_connected(&id));
    // The server went away and came back: the next call connects again by itself.
    r.sshd.restart();
    std::thread::sleep(Duration::from_millis(200));
    assert!(r.env.node.is_dir(&r.root));
    assert!(r.env.node.exists(&r.root));
}

// ------------------------------------------------------------------ files

#[cfg(unix)]
#[test]
fn write_atomic_keeps_the_file_and_reports_missing_permission() {
    use std::os::unix::fs::{MetadataExt, PermissionsExt};
    let Some(r) = remote() else { return };
    let node = r.env.node.as_ref();
    let dir = r.work.path().join("files");
    node.mkdir_all(&dir).unwrap();
    let file = dir.join("svnserve.conf");
    node.write_atomic(&file, b"one\n").unwrap();
    assert_eq!(node.read(&file).unwrap(), b"one\n");
    assert_eq!(std::fs::metadata(&file).unwrap().mode() & 0o777, 0o644);
    // Mode 640 and the inode survive a rewrite.
    node.set_mode(&file, 0o640).unwrap();
    assert_eq!(node.file_mode(&file), Some(0o640));
    let before = std::fs::metadata(&file).unwrap();
    node.write_atomic(&file, "two 中文\n".as_bytes()).unwrap();
    let after = std::fs::metadata(&file).unwrap();
    assert_eq!(std::fs::read_to_string(&file).unwrap(), "two 中文\n");
    assert_eq!(after.mode() & 0o777, 0o640, "mode kept");
    assert_eq!(after.ino(), before.ino(), "same inode");
    assert_eq!(after.uid(), before.uid());
    // The old content was copied to .opensvn-backups first; no temporary file is left.
    let backups: Vec<_> = std::fs::read_dir(dir.join(".opensvn-backups")).unwrap().flatten().collect();
    assert_eq!(backups.len(), 1);
    assert_eq!(std::fs::read(backups[0].path()).unwrap(), b"one\n");
    assert!(std::fs::read_dir(&dir).unwrap().flatten().all(|e| !e.file_name().to_string_lossy().contains("opensvn-tmp")));
    // Files the business code backs up itself get no second copy.
    node.write_atomic(&dir.join("passwd"), b"[users]\n").unwrap();
    node.write_atomic(&dir.join("passwd"), b"[users]\na = b\n").unwrap();
    assert_eq!(std::fs::read_dir(dir.join(".opensvn-backups")).unwrap().count(), 1);
    // Replace keeps the target's inode as well.
    let tmp = dir.join("authz.opensvn-new");
    node.write_atomic(&tmp, b"new text\n").unwrap();
    let target_ino = std::fs::metadata(&file).unwrap().ino();
    node.replace(&tmp, &file).unwrap();
    assert!(!tmp.exists());
    assert_eq!(std::fs::read_to_string(&file).unwrap(), "new text\n");
    assert_eq!(std::fs::metadata(&file).unwrap().ino(), target_ino);
    assert_eq!(std::fs::metadata(&file).unwrap().mode() & 0o777, 0o640);

    // No write permission: a remote_permission error with the path and a command to run by hand.
    if unsafe { libc::geteuid() } != 0 {
        let locked = r.work.path().join("locked");
        std::fs::create_dir_all(&locked).unwrap();
        std::fs::write(locked.join("existing"), "x").unwrap();
        std::fs::set_permissions(&locked, std::fs::Permissions::from_mode(0o555)).unwrap();
        let err = node.write_atomic(&locked.join("new.conf"), b"x").unwrap_err();
        assert_eq!(err.kind, ErrorKind::RemotePermission);
        let json = serde_json::to_value(&err).unwrap();
        assert_eq!(json["path"], locked.to_str().unwrap());
        let fix = json["fix_command"].as_str().unwrap();
        assert!(fix.starts_with("sudo chown ") && fix.contains(&r.sshd.user), "{fix}");
        assert!(json["fix_note"].as_str().unwrap().contains("sudo"));
        // Overwriting an existing file in it fails the same way, and leaves no temporary file.
        let err = node.write_atomic(&locked.join("existing"), b"y").unwrap_err();
        assert_eq!(err.kind, ErrorKind::RemotePermission);
        assert_eq!(std::fs::read_to_string(locked.join("existing")).unwrap(), "x");
        assert_eq!(std::fs::read_dir(&locked).unwrap().count(), 1);
        // Reading a file nobody may read.
        std::fs::set_permissions(&locked, std::fs::Permissions::from_mode(0o755)).unwrap();
        std::fs::set_permissions(locked.join("existing"), std::fs::Permissions::from_mode(0o000)).unwrap();
        let err = node.read(&locked.join("existing")).unwrap_err();
        assert_eq!(err.kind, ErrorKind::RemotePermission);
        assert!(serde_json::to_value(&err).unwrap()["fix_command"].as_str().unwrap().starts_with("sudo chmod"));
        std::fs::set_permissions(locked.join("existing"), std::fs::Permissions::from_mode(0o644)).unwrap();
        assert!(node.mkdir_all(&locked.join("sub/deeper")).is_ok());
    }

    // Odd names go through quoting untouched, and nothing outside the target is touched.
    let odd = dir.join("it's a $HOME `x` file");
    node.write_atomic(&odd, b"odd").unwrap();
    assert_eq!(std::fs::read(&odd).unwrap(), b"odd");
    let names: Vec<String> = node.list_dir(&dir).unwrap().into_iter().map(|e| e.name).collect();
    assert!(names.contains(&"it's a $HOME `x` file".to_string()));
    assert!(node.list_dir(&dir).unwrap().iter().any(|e| e.name == ".opensvn-backups" && e.is_dir));
    // No trash on a server; refusing to remove a top-level directory.
    assert!(node.trash(&file).is_err());
    assert!(node.remove_dir_all(Path::new("/tmp")).is_err());
    assert!(node.remove_dir_all(Path::new("/")).is_err());
    node.remove_dir_all(&dir).unwrap();
    assert!(!dir.exists());
    assert!(node.dir_size(&r.root) < 1024 * 1024);
}

// ------------------------------------------------------------------ the whole thing, remotely

const TEAM_AUTHZ: &str = "[groups]\nadmins = root1\ndev = dev1\n\n[/]\n@admins = rw\n@dev = rw\n";

#[test]
fn repositories_users_permissions_hooks_backups_restore_and_delete_work_remotely() {
    let Some(r) = remote() else { return };
    let env = &r.env;
    // A repository with the standard layout, created by svnadmin / svnmucc on the server.
    let created = repos::create(env, "proj", true).unwrap();
    assert_eq!(created.youngest, Some(1));
    assert!(created.size_bytes > 0);
    assert_eq!(repos::list_names(env).unwrap(), ["proj"]);
    assert!(repos::create(env, "PROJ", false).is_err_and(|e| e.kind == ErrorKind::DuplicateName));
    let tree: Vec<String> = repos::tree(env, "proj", "/").unwrap().into_iter().map(|e| e.name).collect();
    assert_eq!(tree, ["branches", "tags", "trunk"]);
    let info = repos::info(env, "proj").unwrap();
    assert_eq!(info.auth_access.as_deref(), Some("write"));
    assert!(info.fs_format.is_some());

    // Users and groups; the passwd file is private.
    users::add_user(env, "root1", Some(ADMIN_PW)).unwrap();
    users::add_user(env, "dev1", Some(DEV_PW)).unwrap();
    assert_eq!(env.node.file_mode(&env.passwd_path()), Some(0o600));
    authz::save_text(env, TEAM_AUTHZ, SaveOptions { base_sha: None, check_lockout: true }).unwrap();
    let overview = users::overview(env).unwrap();
    assert_eq!(overview.users.len(), 2);

    // The preview of a permission change has removed and added lines.
    let changed = TEAM_AUTHZ.replace("@dev = rw", "@dev = r");
    let preview = authz::preview(env, &changed, None).unwrap();
    assert!(preview.valid && preview.changed);
    assert!(preview.diff.lines().any(|l| l.starts_with("-@dev = rw")), "{}", preview.diff);
    assert!(preview.diff.lines().any(|l| l.starts_with("+@dev = r")), "{}", preview.diff);
    let saved = authz::save_text(env, &changed, SaveOptions { base_sha: Some(&preview.current_sha256), check_lockout: true }).unwrap();
    assert!(saved.backup.is_some());
    assert_eq!(authz::read_current(env).unwrap().0, changed);
    // A concurrent change is noticed.
    let stale = authz::save_text(env, TEAM_AUTHZ, SaveOptions { base_sha: Some(&preview.current_sha256), check_lockout: true });
    assert_eq!(stale.unwrap_err().kind, ErrorKind::AuthzChanged);
    // Two saves, two backups (the first is the default file, the second is TEAM_AUTHZ).
    let list = authz::backups(env).unwrap();
    assert_eq!(list.len(), 2);
    let team_backup = list.iter().find(|b| authz::backup_text(env, &b.id).unwrap() == TEAM_AUTHZ).expect("backup of the first save");
    let back = authz::rollback(env, &team_backup.id, None).unwrap();
    assert_eq!(authz::read_current(env).unwrap().0, TEAM_AUTHZ);
    assert!(back.backup.is_some());

    // Protect a branch.
    let params = ProtectParams {
        repo: None,
        target: "/trunk".into(),
        admin_group: "admins".into(),
        writable: vec!["src".into()],
        restricted_groups: vec!["dev".into()],
    };
    let protected = authz::protect_text(TEAM_AUTHZ, &params).unwrap();
    authz::save_text(env, &protected, SaveOptions { base_sha: None, check_lockout: true }).unwrap();
    let (text, _) = authz::read_current(env).unwrap();
    assert!(text.contains("[/trunk]"));

    // The merge-guard hook: installed, self-tested with svnmucc on the server, permissions repairable.
    let cfg = HookConfig { admins: vec!["root1".into()], protected: vec!["/trunk".into()], message: "只有管理员可以合并 $(x) 'q'".into() };
    let status = hooks::install(env, "proj", &cfg).unwrap();
    assert!(status.installed);
    let report = hooks::selftest(env, "proj").unwrap();
    assert_eq!(report.method, "svnmucc");
    assert!(report.ok, "{report:?}");
    let hooks_dir = env.repo_path("proj").join("hooks");
    env.node.set_mode(&hooks_dir.join(hooks::GUARD_SH), 0o644).unwrap();
    assert_eq!(hooks::status(env, "proj").unwrap().permission_issues, vec![hooks::GUARD_SH.to_string()]);
    assert_eq!(hooks::fix_permissions(env, "proj").unwrap(), vec![hooks::GUARD_SH.to_string()]);
    assert!(hooks::status(env, "proj").unwrap().permission_issues.is_empty());
    assert!(hooks::selftest(env, "proj").unwrap().ok);
    assert!(!hooks::uninstall(env, "proj").unwrap().installed);

    // Backup, a later commit, then restore (svnserve is not running for this root).
    let repo_url = file_url(&env.repo_path("proj"));
    let events = std::sync::Mutex::new(Vec::new());
    let entry = backup::create(env, "proj", "manual", &|p| events.lock().unwrap().push(p.phase)).unwrap();
    assert!(entry.ok && entry.size_bytes > 0);
    assert_eq!(entry.revision, Some(1));
    assert!(r.work.path().join("svn-backups/proj").join(&entry.id).join("format").exists());
    assert_eq!(events.lock().unwrap().first(), Some(&"start"));
    assert_eq!(events.lock().unwrap().last(), Some(&"done"));
    assert_eq!(backup::list(env, Some("proj")).unwrap().len(), 1);
    svnmucc(&["-m", "after the backup", "put", "/dev/null", &format!("{repo_url}/trunk/late.txt")]);
    let wrong = backup::restore(env, &Manager::new(), "proj", &entry.id, "other", &|_| {});
    assert_eq!(wrong.unwrap_err().kind, ErrorKind::ConfirmMismatch);

    // A running svnserve whose -r covers the repository refuses the restore.
    let port = free_port().to_string();
    let mut svnserve = Command::new(local_tool("svnserve"))
        .args(["-d", "--foreground", "-r", &r.root.to_string_lossy(), "--listen-port", &port, "--listen-host", "127.0.0.1"])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .unwrap();
    std::thread::sleep(Duration::from_millis(500));
    let busy = backup::restore(env, &Manager::new(), "proj", &entry.id, "proj", &|_| {});
    let _ = svnserve.kill();
    let _ = svnserve.wait();
    let busy = busy.unwrap_err();
    assert_eq!(busy.kind, ErrorKind::ServerBusy);
    assert!(busy.message.contains("请先在服务器上停掉 svnserve"));
    assert_eq!(serde_json::to_value(&busy).unwrap()["fix_command"], "sudo systemctl stop svnserve");
    std::thread::sleep(Duration::from_millis(300));

    let restored = backup::restore(env, &Manager::new(), "proj", &entry.id, "proj", &|_| {}).unwrap();
    assert_eq!(restored.revision_before, Some(2));
    assert_eq!(restored.revision_after, Some(1));
    assert!(!restored.restarted);
    let kept = restored.old_copy.expect("no trash on a server: the old copy becomes a backup");
    assert!(Path::new(&kept).join("format").exists());
    assert!(kept.starts_with(&format!("{}/", ssh::rp(&r.work.path().join("svn-backups/proj")))), "{kept}");
    assert!(repos::list_names(env).unwrap() == ["proj"], "the kept copy is not listed as a repository");
    assert!(std::fs::read_dir(&r.root).unwrap().all(|e| !e.unwrap().file_name().to_string_lossy().contains("opensvn-restore")));
    let before = backup::list(env, Some("proj")).unwrap();
    let old = before.iter().find(|b| b.how == "before-restore").expect("listed as a backup");
    assert!(old.ok && old.revision == Some(2) && old.size_bytes > 0 && !old.path.contains('\\'));
    assert_eq!(before.len(), 2);
    // The retention keeps the newest N of the scheduled and before-restore ones, never the manual one.
    assert_eq!(backup::prune_scheduled(env, "proj", 1).unwrap(), 0);
    assert!(backup::list(env, Some("proj")).unwrap().iter().any(|b| b.how == "manual"));

    // Delete: a backup first, then gone.
    let deleted = repos::delete(env, "proj", "proj", true).unwrap();
    let kept_backup = deleted.backup.expect("backed up first");
    assert_eq!(kept_backup.how, "before-delete");
    assert!(!env.repo_path("proj").exists());
    let all = backup::list(env, Some("proj")).unwrap();
    assert_eq!(all.len(), 3);
    assert!(all.iter().all(|b| b.ok));
    // Without the backup it is just removed.
    repos::create(env, "tmp1", false).unwrap();
    let plain = repos::delete(env, "tmp1", "tmp1", false).unwrap();
    assert!(plain.backup.is_none());
    assert!(!env.repo_path("tmp1").exists());
    assert_eq!(repos::delete(env, "tmp1", "tmp1", true).unwrap_err().kind, ErrorKind::NotFound);
    // The deleted repository can be brought back from its backup directory with hotcopy.
    assert!(Path::new(&kept_backup.path).join("format").exists());
}

#[test]
fn a_missing_tool_comes_with_the_command_to_install_it() {
    let Some(r) = remote() else { return };
    // A tool that does not exist gets a hint; the command depends on /etc/os-release, absent on macOS.
    let err = super::tools::require(r.env.node.as_ref(), "svn-no-such-tool").expect_err("missing");
    assert_eq!(err.kind, ErrorKind::ToolMissing);
    let json = serde_json::to_value(&err).unwrap();
    assert!(json["fix_note"].as_str().unwrap().contains("sudo"));
    if !Path::new("/etc/os-release").exists() {
        assert!(json.get("fix_command").is_none());
        assert!(err.message.contains("用系统的包管理器安装 subversion"));
    }
    let report = super::tools::report(r.env.node.as_ref(), true);
    assert!(report.missing.is_empty(), "{:?}", report.missing);
    assert!(report.tools.iter().any(|t| t.name == "svnadmin" && t.found.is_some()));
}

#[test]
fn cancelling_ends_the_process_on_the_server() {
    let Some(r) = remote() else { return };
    let cancel = std::sync::atomic::AtomicBool::new(false);
    let mut pid = String::new();
    let started = Instant::now();
    let args = vec!["-c".to_string(), "echo $$; exec sleep 60".to_string()];
    let e = r
        .env
        .node
        .run_cancellable(Path::new("/bin/sh"), &args, Duration::from_secs(120), &cancel, &mut |line| {
            pid = line.to_string();
            cancel.store(true, Ordering::SeqCst);
        })
        .unwrap_err();
    assert_eq!(e.kind, ErrorKind::Cancelled);
    assert!(started.elapsed() < Duration::from_secs(20), "{:?}", started.elapsed());
    assert!(!pid.is_empty());
    assert!(!Command::new("kill").args(["-0", &pid]).output().unwrap().status.success(), "process {pid} is gone");
}

#[test]
fn disable_access_notes_and_verify_work_remotely() {
    let Some(r) = remote() else { return };
    let env = &r.env;
    repos::create(env, "proj", true).unwrap();
    users::add_user(env, "root1", Some(ADMIN_PW)).unwrap();
    users::add_user(env, "dev1", Some(DEV_PW)).unwrap();
    authz::save_text(env, TEAM_AUTHZ, SaveOptions { base_sha: None, check_lockout: true }).unwrap();
    users::disable(env, "dev1").unwrap();
    assert!(env.read_text(&env.passwd_path()).unwrap().contains("# OPENSVN-DISABLED dev1 = "));
    assert_eq!(env.node.file_mode(&env.passwd_path()), Some(0o600));
    let access = super::access::user_access(env, "dev1").unwrap();
    assert!(access.disabled && access.repos[0].summary == "rw");
    users::enable(env, "dev1").unwrap();
    super::notes::set(env, super::notes::Kind::Repo, "proj", "远程").unwrap();
    assert_eq!(super::notes::get(env).unwrap().repos["proj"], "远程");
    let mut phases = Vec::new();
    let report = super::verify::repository(env, "proj", &mut |p| phases.push((p.phase, p.revision))).unwrap();
    assert!(report.result.ok && report.save_error.is_none(), "{report:?}");
    assert_eq!(phases.last(), Some(&("done", 1)));
    assert!(super::verify::status(env).unwrap().repos["proj"].ok);
}

#[cfg(unix)]
#[test]
fn dumps_and_loads_are_streamed_and_the_schedule_runs_over_ssh() {
    use super::dump::{self, DumpParams, LoadParams};
    let Some(r) = remote() else { return };
    let env = &r.env;
    // More than any buffer on the way (channel window 2 MB).
    super::dump_tests::seed(env, r.work.path(), 8 << 20);
    let local = r.work.path().join("here.dump");
    let there = r.work.path().join("there.dump");
    let dump_to = |target: &str, path: &Path| DumpParams {
        repo: "proj".into(),
        target: target.into(),
        path: path.to_string_lossy().into_owned(),
        from: None,
        to: None,
        deltas: false,
        overwrite: false,
    };
    let load_from = |repo: &str, source: &str, path: &Path| LoadParams {
        repo: repo.into(),
        source: source.into(),
        path: path.to_string_lossy().into_owned(),
        new_uuid: false,
        bypass_prop_validation: false,
    };
    let mut last = 0;
    let done = dump::dump(env, &dump_to("local", &local), &mut |p| last = p.revision).unwrap();
    assert!(done.bytes > 8 << 20 && last == 3, "{done:?}");
    let on_server = dump::dump(env, &dump_to("server", &there), &mut |_| {}).unwrap();
    assert_eq!(on_server.bytes, done.bytes);
    assert!(super::dump_tests::partials(r.work.path()).is_empty());
    let looked = dump::load_check(env, "server", there.to_str().unwrap()).unwrap();
    assert_eq!((looked.bytes, looked.first_revision, looked.problem), (done.bytes, Some(0), None));
    assert_eq!(dump::load_check(env, "server", "/no/such.dump").unwrap_err().kind, ErrorKind::NotFound);
    for (name, source, file) in [("up", "local", &local), ("kept", "server", &there)] {
        dump::load(env, &load_from(name, source, file), &mut |_| {}).unwrap();
        super::dump_tests::assert_same(env, "proj", name);
    }

    // Cancelled in the middle: no file, no repository, and the connection still works.
    for (target, path) in [("local", r.work.path().join("c1.dump")), ("server", r.work.path().join("c2.dump"))] {
        let e = dump::dump(env, &dump_to(target, &path), &mut |p| {
            if p.phase == "start" {
                dump::cancel(&env.cfg.id, "proj");
            }
        })
        .unwrap_err();
        assert_eq!(e.kind, ErrorKind::Cancelled);
        assert!(!path.exists() && super::dump_tests::partials(r.work.path()).is_empty());
    }
    for (name, source, file) in [("half1", "local", &local), ("half2", "server", &there)] {
        let e = dump::load(env, &load_from(name, source, file), &mut |p| {
            if p.phase == "start" {
                dump::cancel(&env.cfg.id, name);
            }
        })
        .unwrap_err();
        assert_eq!(e.kind, ErrorKind::Cancelled);
        assert!(!env.repo_path(name).exists());
    }

    // The schedule, installed and run through SSH with a fake crontab.
    let crontab = super::cron_tests::fake_crontab(r.work.path());
    let mut cfg = env.cfg.clone();
    cfg.backup_dir = r.work.path().join("srv-backups").to_string_lossy().into_owned();
    let env = Env::new(env.node.clone(), cfg);
    let plan = super::cron::Plan { time: "02:00".into(), weekdays: vec![], keep: 2 };
    assert!(super::cron::save(&env, &crontab, &plan).unwrap().installed);
    let mut seen = Vec::new();
    let last = super::cron::run_now(&env, &crontab, &mut |p| seen.push((p.phase, p.repo))).unwrap().unwrap();
    assert_eq!(last.trigger, "manual");
    assert_eq!(last.repos.len(), 3);
    assert!(last.repos.iter().all(|x| x.ok), "{last:?}");
    assert!(seen.contains(&("ok", Some("proj".to_string()))) && seen.last().unwrap().0 == "done");
    let e = super::cron::run_now(&env, &crontab, &mut |p| {
        if p.phase == "start" {
            super::cron::cancel(&env.cfg.id);
        }
    })
    .unwrap_err();
    assert_eq!(e.kind, ErrorKind::Cancelled);
    let status = super::cron::get(&env, &crontab).unwrap();
    assert!(!status.running, "{status:?}");
    assert!(!env.backup_root().join(".opensvn/lock").exists());
}

// ------------------------------------------------------------------ the rpc layer

async fn call(ctx: &Ctx, method: &str, params: Value) -> Result<Value, crate::svn::error::CommandError> {
    super::api::dispatch(ctx, method, params).await.expect("a server method")
}

#[tokio::test]
async fn rpc_remote_node_flow() {
    let Some(sshd) = Sshd::start() else { return };
    let work = tempfile::tempdir().unwrap();
    let (ctx, _rx) = Ctx::for_test(work.path().join("config"));
    let root = work.path().join("srvroot");
    std::fs::create_dir_all(&root).unwrap();
    let body = json!({
        "name": "生产服务器", "host": "127.0.0.1", "sshPort": sshd.port, "user": sshd.user, "auth": "key",
        "keyPath": sshd.client_key(), "secret": PASS, "root": root,
    });

    // Unknown host: nothing saved, the probe carries the fingerprint.
    let first = call(&ctx, "server_node_add", body.clone()).await.unwrap();
    assert_eq!(first["saved"], false);
    assert_eq!(first["probe"]["steps"][0]["kind"], "ssh_host_unknown");
    let fp = first["probe"]["fingerprint"].clone();
    assert_eq!(fp["algo"], "ED25519");
    let probe_only = call(&ctx, "server_node_probe", body.clone()).await.unwrap();
    assert_eq!(probe_only["steps"].as_array().unwrap().len(), 1);
    call(&ctx, "server_node_trust", json!({ "host": "127.0.0.1", "sshPort": sshd.port, "algo": fp["algo"], "sha256": fp["sha256"] }))
        .await
        .unwrap();
    let added = call(&ctx, "server_node_add", body).await.unwrap();
    assert_eq!(added["saved"], true, "{added}");
    let node = added["node"]["id"].as_str().unwrap().to_string();
    assert_eq!(added["node"]["root"], root.to_str().unwrap());
    assert_eq!(added["probe"]["steps"].as_array().unwrap().len(), 4);
    let checked = call(&ctx, "server_node_probe", json!({ "node": node })).await.unwrap();
    assert_eq!(checked["steps"].as_array().unwrap().iter().filter(|s| s["ok"] == true).count(), 4);

    // `server_nodes` lists it, without any secret.
    let nodes = call(&ctx, "server_nodes", json!({})).await.unwrap();
    assert_eq!(nodes.as_array().unwrap().len(), 2);
    assert!(!nodes.to_string().contains(PASS));
    assert_eq!(nodes[1]["kind"], "ssh");

    // Repositories on the remote node.
    let created = call(&ctx, "repo_admin_create", json!({ "node": node, "name": "p1", "standardLayout": true })).await.unwrap();
    assert_eq!(created["youngest"], 1);
    let listed = call(&ctx, "repo_admin_list", json!({ "node": node })).await.unwrap();
    assert_eq!(listed[0]["name"], "p1");
    let url = call(&ctx, "repo_admin_url", json!({ "node": node, "name": "p1" })).await.unwrap();
    assert_eq!(url["local"], "svn://127.0.0.1/p1");
    assert_eq!(url["lan"].as_array().unwrap().len(), 0);
    let tools = call(&ctx, "server_tools", json!({ "node": node })).await.unwrap();
    assert!(tools["missing"].as_array().unwrap().is_empty());

    // svnserve on a remote node is only looked at.
    let status = call(&ctx, "server_status", json!({ "node": node })).await.unwrap();
    assert_eq!(status["remote"], true);
    assert_eq!(status["ssh"], format!("{}@127.0.0.1:{}", sshd.user, sshd.port));
    assert_eq!(status["fingerprint"]["sha256"], fp["sha256"]);
    for method in ["server_start", "server_stop", "server_autostart", "server_firewall"] {
        let err = call(&ctx, method, json!({ "node": node })).await.unwrap_err();
        assert_eq!(err.kind, ErrorKind::RemoteManaged, "{method}");
        assert!(err.message.contains("由服务器自己管理"));
    }

    // Settings of the node: a new name, a bad port refused, a connection change reconnects.
    let set = call(&ctx, "server_node_set", json!({ "node": node, "patch": { "name": "改过的名字" } })).await.unwrap();
    assert_eq!(set["name"], "改过的名字");
    assert!(call(&ctx, "server_node_set", json!({ "node": node, "patch": { "ssh_port": 0 } })).await.is_err());
    assert!(call(&ctx, "server_node_set", json!({ "node": node, "patch": { "root": "relative" } })).await.is_err());
    assert!(call(&ctx, "server_node_set", json!({ "node": "local", "patch": { "host": "x" } })).await.is_err());
    let moved = call(&ctx, "server_node_set", json!({ "node": node, "patch": { "root": root.join("deeper") } })).await.unwrap();
    assert!(moved["root"].as_str().unwrap().ends_with("/deeper"));
    call(&ctx, "server_node_set", json!({ "node": node, "patch": { "root": root } })).await.unwrap();

    // Deleting asks for the name, backs up first and says where.
    let wrong = call(&ctx, "repo_admin_delete", json!({ "node": node, "name": "p1", "confirm": "x" })).await.unwrap_err();
    assert_eq!(wrong.kind, ErrorKind::ConfirmMismatch);
    let deleted = call(&ctx, "repo_admin_delete", json!({ "node": node, "name": "p1", "confirm": "p1" })).await.unwrap();
    assert_eq!(deleted["backup"]["how"], "before-delete");
    let backups = call(&ctx, "backup_list", json!({ "node": node, "repo": "p1" })).await.unwrap();
    assert_eq!(backups.as_array().unwrap().len(), 1);

    // The local node cannot be removed; a remote one can, and its secret goes.
    assert!(call(&ctx, "server_node_remove", json!({ "node": "local" })).await.is_err());
    call(&ctx, "server_node_remove", json!({ "node": node })).await.unwrap();
    assert_eq!(ssh::secret_store().get(&node), None);
    assert_eq!(call(&ctx, "server_nodes", json!({})).await.unwrap().as_array().unwrap().len(), 1);
    assert_eq!(call(&ctx, "repo_admin_list", json!({ "node": node })).await.unwrap_err().kind, ErrorKind::NotFound);
    assert!(!all_text_under(&work.path().join("config")).contains(PASS));
}

#[test]
fn memory_store_is_what_tests_use() {
    // Tests never reach the real keychain.
    let store = MemoryStore::default();
    use ssh::SecretStore;
    store.set("a", "b").unwrap();
    assert_eq!(store.get("a").as_deref(), Some("b"));
    store.delete("a");
    assert_eq!(store.get("a"), None);
    ssh::secret_store().set("unit-test-account", "x").unwrap();
    assert_eq!(ssh::secret_store().get("unit-test-account").as_deref(), Some("x"));
    ssh::secret_store().delete("unit-test-account");
}

#[test]
fn opensvn_keyring_memory_keeps_secrets_out_of_the_system_keychain() {
    let store = ssh::store_for(Some("memory"));
    store.set("ssh-test-account", "s3cret").unwrap();
    assert_eq!(store.get("ssh-test-account").as_deref(), Some("s3cret"));
    store.delete("ssh-test-account");
    assert_eq!(store.get("ssh-test-account"), None);
}
