// Tests of the access and history features against throw-away repositories (file:// URLs),
// certificates and keys made on the spot, and fake ssh programs. Nothing touches the real ~/.ssh,
// the real keychain or the network. Skipped (with a note) when a needed tool is missing.

use std::path::{Path, PathBuf};
use std::process::Command;

use super::bugtraq::{self, ManualRule};
use super::clientcert::{self, CertUse};
use super::history::{self, Fields, Range, RepoRef, SearchSpec, SyncMode, SyncOptions};
use super::sshconn::{self, SshProgram, SshTools};
use super::wcformat;
use crate::rpc::Ctx;
use crate::snapshot::tests::{none, svn, tools_available, Fixture};
use crate::svn::error::{CommandError, ErrorKind};
use crate::svn::net::NetSession;
use crate::svn::operations as ops;

fn have(tool: &str) -> bool {
    Command::new(tool).arg("-h").output().is_ok() || Command::new(tool).arg("version").output().is_ok()
}

fn run(program: &str, args: &[&str], cwd: &Path) -> String {
    let out = Command::new(program).args(args).current_dir(cwd).output().unwrap_or_else(|e| panic!("{program}: {e}"));
    assert!(out.status.success(), "{program} {args:?}: {}", String::from_utf8_lossy(&out.stderr));
    String::from_utf8_lossy(&out.stdout).into_owned()
}

fn tmp() -> tempfile::TempDir {
    tempfile::tempdir().unwrap()
}

// ---- A: working copy format ---------------------------------------------------------------------

/// Make the working copy look as if an older (30) or newer (99) svn had made it.
fn fake_format(wc: &str, format: i64) {
    let conn = rusqlite::Connection::open(Path::new(wc).join(".svn/wc.db")).unwrap();
    if format < 31 {
        conn.execute_batch("ALTER TABLE NODES DROP COLUMN inherited_props;").unwrap();
    }
    conn.execute_batch(&format!("PRAGMA user_version = {format};")).unwrap();
}

#[tokio::test]
async fn an_old_working_copy_is_named_and_can_be_upgraded() {
    if !tools_available() {
        return;
    }
    let fx = Fixture::new();
    let wc = fx.seeded("wc", &[("a.txt", "a\n")]);
    std::fs::write(Path::new(&wc).join("a.txt"), "local change\n").unwrap();
    assert_eq!(wcformat::check(&wc).unwrap().state, "ok");
    fake_format(&wc, 30);

    // Every path that asks svn gets the same error.
    for result in [ops::status(&wc).await.map(|_| ()), ops::info(&wc).await.map(|_| ())] {
        let error = CommandError::from(result.unwrap_err());
        assert_eq!(error.kind, ErrorKind::WcTooOld);
        let json = serde_json::to_value(&error).unwrap();
        assert_eq!((json["wc_format"].as_u64(), json["expected_format"].as_u64()), (Some(30), Some(31)));
        assert_eq!(json["wc_svn_version"], "1.7");
        assert!(json["svn_version"].as_str().unwrap().starts_with("1."));
    }
    let check = wcformat::check(&wc).unwrap();
    assert_eq!((check.state, check.format, check.expected_format), ("too_old", 30, Some(31)));
    // A subdirectory finds its root.
    std::fs::create_dir_all(Path::new(&wc).join("sub")).unwrap();
    assert_eq!(wcformat::check(&format!("{wc}/sub")).unwrap().format, 30);

    // The workspace list still takes it, so it can be upgraded from the app.
    let cfg = fx.env.config_dir.clone();
    let entry = crate::svn::store::add_workspace(&cfg, &wc).await.unwrap();
    assert_eq!(entry.path, wc);
    let described = crate::svn::store::describe(entry).await;
    assert_eq!(described.error.as_ref().map(|e| e.kind), Some(ErrorKind::WcTooOld));

    let (ctx, mut rx) = Ctx::for_test(cfg);
    let result = crate::access::cmds::svn_upgrade(&ctx, wc.clone()).await.unwrap();
    assert_eq!((result.format_before, result.format_after), (Some(30), Some(31)));
    assert_eq!(result.upgraded, 1);
    let mut lines = Vec::new();
    while let Ok(line) = rx.try_recv() {
        let v: serde_json::Value = serde_json::from_str(&line).unwrap();
        if v["event"] == "svn-progress" {
            assert_eq!(v["payload"]["op"], "upgrade");
            lines.push(v["payload"]["line"].as_str().unwrap().to_string());
        }
    }
    assert!(lines.iter().any(|l| l.starts_with("Upgraded")), "{lines:?}");
    // The files and the local change are as they were; svn works again.
    assert_eq!(std::fs::read_to_string(Path::new(&wc).join("a.txt")).unwrap(), "local change\n");
    let status = ops::status(&wc).await.unwrap();
    assert!(status.iter().any(|s| s.path == "a.txt" && s.status_code == "modified"));
    assert_eq!(wcformat::check(&wc).unwrap().state, "ok");
}

#[tokio::test]
async fn a_working_copy_from_a_newer_svn_is_named() {
    if !tools_available() {
        return;
    }
    let fx = Fixture::new();
    let wc = fx.seeded("wc", &[("a.txt", "a\n")]);
    fake_format(&wc, 99);
    let error = CommandError::from(ops::status(&wc).await.unwrap_err());
    assert_eq!(error.kind, ErrorKind::WcTooNew);
    let json = serde_json::to_value(&error).unwrap();
    assert_eq!(json["wc_format"], 99);
    assert_eq!(json["expected_format"], 31);
    assert!(json["svn_version"].as_str().unwrap().starts_with("1."));
    assert!(json.get("wc_svn_version").is_none());
    assert_eq!(wcformat::check(&wc).unwrap().state, "too_new");
    // Upgrading it is not possible: svn says so, and OpenSvn does not call it too old.
    let (ctx, _rx) = Ctx::for_test(fx.env.config_dir.clone());
    let failed = crate::access::cmds::svn_upgrade(&ctx, wc).await.unwrap_err();
    assert_eq!(failed.kind, ErrorKind::WcTooNew);
}

// ---- B: client certificates -------------------------------------------------------------------------

struct Pki {
    dir: tempfile::TempDir,
}

impl Pki {
    fn path(&self, name: &str) -> String {
        self.dir.path().join(name).to_string_lossy().into_owned()
    }

    /// A self-signed certificate `CN=cn` valid for `days` days (or, with `dates`, between them).
    fn new(cn: &str, days: u32, dates: Option<(&str, &str)>) -> Option<Pki> {
        if !have("openssl") {
            eprintln!("skipping: openssl not available");
            return None;
        }
        let dir = tmp();
        let (key, crt) = (dir.path().join("k.pem"), dir.path().join("c.pem"));
        let mut args: Vec<String> = ["req", "-x509", "-utf8", "-newkey", "rsa:2048", "-nodes", "-keyout", key.to_str().unwrap(), "-out", crt.to_str().unwrap(), "-subj"]
            .iter()
            .map(|s| s.to_string())
            .collect();
        args.push(format!("/CN={cn}/O=Yunhe Tech"));
        match dates {
            Some((from, to)) => args.extend(["-not_before".into(), from.into(), "-not_after".into(), to.into()]),
            None => args.extend(["-days".into(), days.to_string()]),
        }
        let refs: Vec<&str> = args.iter().map(String::as_str).collect();
        let out = Command::new("openssl").args(&refs).output().unwrap();
        if !out.status.success() {
            eprintln!("skipping: openssl cannot make this certificate: {}", String::from_utf8_lossy(&out.stderr));
            return None;
        }
        Some(Pki { dir })
    }

    fn p12(&self, name: &str, pass: &str, legacy: bool) -> String {
        let out = self.path(name);
        let (key, crt) = (self.path("k.pem"), self.path("c.pem"));
        let passout = format!("pass:{pass}");
        let mut args = vec!["pkcs12", "-export", "-inkey", &key, "-in", &crt, "-out", &out, "-passout", &passout];
        if legacy {
            args.extend(["-certpbe", "PBE-SHA1-3DES", "-keypbe", "PBE-SHA1-3DES", "-macalg", "sha1"]);
        }
        run("openssl", &args, self.dir.path());
        out
    }

    fn p12_without_key(&self, name: &str, pass: &str) -> String {
        let out = self.path(name);
        let crt = self.path("c.pem");
        let passout = format!("pass:{pass}");
        run("openssl", &["pkcs12", "-export", "-nokeys", "-in", &crt, "-out", &out, "-passout", &passout], self.dir.path());
        out
    }
}

#[test]
fn a_p12_is_read_locally_with_its_failures_told_apart() {
    let Some(pki) = Pki::new("林致远", 90, None) else { return };
    for legacy in [false, true] {
        let file = pki.p12(if legacy { "legacy.p12" } else { "modern.p12" }, "s3cret", legacy);
        let details = clientcert::inspect(&file, "s3cret").unwrap_or_else(|e| panic!("legacy={legacy}: {e:?}"));
        assert_eq!(details.subject, "林致远");
        assert!(details.subject_full.contains("Yunhe Tech"));
        assert!(!details.expired);
        assert!((88..=90).contains(&details.days_left), "{}", details.days_left);
        assert!(details.not_after.ends_with('Z') && details.not_before < details.not_after);
        assert_eq!(details.fingerprint_sha1.split(':').count(), 20);
        let from_openssl = run("openssl", &["x509", "-in", &pki.path("c.pem"), "-noout", "-fingerprint", "-sha1"], pki.dir.path());
        assert!(from_openssl.trim().ends_with(&details.fingerprint_sha1), "{from_openssl} vs {}", details.fingerprint_sha1);
        // Wrong passphrase, and no passphrase for a protected file.
        assert_eq!(clientcert::inspect(&file, "wrong").unwrap_err().kind, ErrorKind::CertBadPassphrase, "legacy={legacy}");
        assert_eq!(clientcert::inspect(&file, "").unwrap_err().kind, ErrorKind::CertBadPassphrase);
    }
    // A file with the certificate only: no private key. So is a plain .crt.
    let nokey = pki.p12_without_key("nokey.p12", "s3cret");
    assert_eq!(clientcert::inspect(&nokey, "s3cret").unwrap_err().kind, ErrorKind::CertNoKey);
    assert_eq!(clientcert::inspect(&pki.path("c.pem"), "").unwrap_err().kind, ErrorKind::CertNoKey);
    // Something else.
    let junk = pki.path("junk.p12");
    std::fs::write(&junk, b"not a certificate").unwrap();
    assert_eq!(clientcert::inspect(&junk, "x").unwrap_err().kind, ErrorKind::InvalidValue);
    assert_eq!(clientcert::inspect(&pki.path("missing.p12"), "x").unwrap_err().kind, ErrorKind::InvalidValue);
    // A p12 made with an empty passphrase opens with an empty one.
    let open = pki.p12("open.p12", "", false);
    assert!(clientcert::inspect(&open, "").is_ok());
}

#[test]
fn an_expired_certificate_says_so() {
    let Some(pki) = Pki::new("old", 1, Some(("20200101000000Z", "20200201000000Z"))) else { return };
    let file = pki.p12("old.p12", "pw", false);
    let details = clientcert::inspect(&file, "pw").unwrap();
    assert!(details.expired);
    assert!(details.days_left < 0);
    assert_eq!(details.not_after, "2020-02-01T00:00:00Z");
}

#[test]
fn saved_certificates_are_listed_replaced_removed_and_reminded_once_a_day() {
    let Some(pki) = Pki::new("Wang", 10, None) else { return };
    let file = pki.p12("w.p12", "pw", false);
    let cfg = tmp();
    let entry = clientcert::set(cfg.path(), "https://SVN-sec.yunhe-tech.cn/repos/x", &file, "pw", true).unwrap();
    assert_eq!(entry.cert.server, "https://svn-sec.yunhe-tech.cn:443");
    assert_eq!((entry.passphrase, entry.file_exists, entry.expires_soon), ("keychain", true, true));
    assert!(entry.days_left <= 10);
    // The passphrase is in the (memory, in tests) keychain, not in the file.
    let stored = std::fs::read_to_string(cfg.path().join(clientcert::STORE_FILE)).unwrap();
    assert!(!stored.contains("pw\""), "{stored}");
    assert!(crate::server::ssh::secret_store().get("client-cert:https://svn-sec.yunhe-tech.cn:443").as_deref() == Some("pw"));

    // A wrong passphrase saves nothing.
    let bad = clientcert::set(cfg.path(), "https://other.test", &file, "nope", true).unwrap_err();
    assert_eq!(bad.kind, ErrorKind::CertBadPassphrase);
    assert_eq!(clientcert::list(cfg.path()).len(), 1);
    // Not remembered: asked each time; typed once it is kept for the run only.
    let asked = clientcert::set(cfg.path(), "other.test:8443", &file, "pw", false).unwrap();
    assert_eq!(asked.passphrase, "memory");
    assert!(crate::server::ssh::secret_store().get("client-cert:https://other.test:8443").is_none());

    let first = clientcert::due_reminders(cfg.path()).unwrap();
    assert_eq!(first.len(), 2);
    assert!(clientcert::due_reminders(cfg.path()).unwrap().is_empty(), "once a day");
    assert_eq!(clientcert::unlock(cfg.path(), "https://other.test:8443", "bad").unwrap_err().kind, ErrorKind::CertBadPassphrase);

    clientcert::remove(cfg.path(), "https://svn-sec.yunhe-tech.cn").unwrap();
    assert!(crate::server::ssh::secret_store().get("client-cert:https://svn-sec.yunhe-tech.cn:443").is_none());
    assert_eq!(clientcert::list(cfg.path()).len(), 1);
    assert!(Path::new(&file).is_file(), "the certificate file stays");
}

#[cfg(unix)]
#[test]
fn the_temporary_config_is_private_links_the_logins_and_goes_away() {
    use std::os::unix::fs::PermissionsExt;
    let original = tmp();
    std::fs::write(original.path().join("config"), "[miscellany]\nglobal-ignores = *.o\n").unwrap();
    std::fs::write(original.path().join("servers"), "[groups]\ncorp = *.corp.test\n\n[corp]\nhttp-proxy-host = proxy.corp.test\n").unwrap();
    std::fs::create_dir_all(original.path().join("auth/svn.simple")).unwrap();
    std::fs::write(original.path().join("auth/svn.simple/abc"), "saved login").unwrap();

    let dir = clientcert::build_temp_config(Some(original.path()), &[CertUse { host: "svn-sec.yunhe-tech.cn", file: "/certs/me.p12", passphrase: "s3cret" }]).unwrap();
    let path = dir.path().to_path_buf();
    let mode = |p: &Path| std::fs::metadata(p).unwrap().permissions().mode() & 0o777;
    assert_eq!(mode(&path), 0o700);
    assert_eq!(mode(&path.join("servers")), 0o600);
    assert_eq!(mode(&path.join("config")), 0o600);
    let servers = std::fs::read_to_string(path.join("servers")).unwrap();
    assert!(servers.contains("http-proxy-host = proxy.corp.test"), "the original servers stay: {servers}");
    assert!(servers.contains("opensvn-cc-0 = svn-sec.yunhe-tech.cn"));
    assert!(servers.contains("ssl-client-cert-file = /certs/me.p12") && servers.contains("ssl-client-cert-password = s3cret"));
    assert_eq!(std::fs::read_to_string(path.join("config")).unwrap(), "[miscellany]\nglobal-ignores = *.o\n");
    // Saved logins are the original ones.
    assert!(std::fs::symlink_metadata(path.join("auth")).unwrap().file_type().is_symlink());
    assert_eq!(std::fs::read_to_string(path.join("auth/svn.simple/abc")).unwrap(), "saved login");
    // The original is untouched.
    assert!(!std::fs::read_to_string(original.path().join("servers")).unwrap().contains("s3cret"));

    // svn reads it (a local command, nothing to do with the server named in it).
    if tools_available() {
        let fx = Fixture::new();
        let out = Command::new("svn").args(["--non-interactive", "--config-dir"]).arg(&path).args(["info", &fx.url]).output().unwrap();
        assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
    }
    drop(dir);
    assert!(!path.exists(), "deleted when the command ends");
    assert!(original.path().join("auth/svn.simple/abc").is_file(), "removing the link leaves the target");
}

#[cfg(unix)]
#[test]
fn a_session_for_a_saved_certificate_keeps_the_passphrase_off_the_command_line() {
    let Some(pki) = Pki::new("Li", 200, None) else { return };
    let file = pki.p12("li.p12", "s3cret", false);
    let cfg = tmp();
    clientcert::set(cfg.path(), "https://session.yunhe-tech.cn", &file, "s3cret", true).unwrap();
    let original = tmp();
    // Another server, a non-https address, and a saved one whose file is gone: no session.
    assert!(clientcert::session_for(cfg.path(), "https://elsewhere.test/r", Some(original.path())).is_none());
    assert!(clientcert::session_for(cfg.path(), "svn://session.yunhe-tech.cn/r", Some(original.path())).is_none());
    let session = clientcert::session_for(cfg.path(), "https://session.yunhe-tech.cn:443/repos/x", Some(original.path())).unwrap();
    assert_eq!(session.server, "https://session.yunhe-tech.cn:443");
    let servers = std::fs::read_to_string(session.dir.path().join("servers")).unwrap();
    assert!(servers.contains("ssl-client-cert-password = s3cret") && servers.contains(&file));
    let dir = session.dir.path().to_path_buf();
    drop(session);
    assert!(!dir.exists());

    // Through NetSession: the arguments name the directory, never the passphrase; it lives as long as the session.
    let mut net = NetSession::none();
    let again = clientcert::session_for(cfg.path(), "https://session.yunhe-tech.cn/r", Some(original.path())).unwrap();
    net.args.push("--config-dir".into());
    net.args.push(again.dir.path().to_string_lossy().into_owned());
    net.client_cert_server = Some(again.server.clone());
    let copy_dir = again.dir.path().to_path_buf();
    net.temp_config = Some(std::sync::Arc::new(again.dir));
    let built = net.build(&["info"], &["https://session.yunhe-tech.cn/r"]);
    assert!(built.iter().all(|a| !a.contains("s3cret")), "{built:?}");
    let clone = net.clone();
    drop(net);
    assert!(copy_dir.exists(), "a copy of the session keeps it");
    drop(clone);
    assert!(!copy_dir.exists());
    std::fs::remove_file(&file).unwrap();
    assert!(clientcert::session_for(cfg.path(), "https://session.yunhe-tech.cn/r", Some(original.path())).is_none());
}

/// `openssl s_server` on a free port; stopped when dropped.
struct TlsServer {
    child: std::process::Child,
    port: u16,
}

impl Drop for TlsServer {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

fn tls_server(pki: &Pki, ask_for_certificate: bool) -> TlsServer {
    let port = std::net::TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap().port();
    let mut cmd = Command::new("openssl");
    cmd.args(["s_server", "-accept", &port.to_string(), "-cert", &pki.path("c.pem"), "-key", &pki.path("k.pem"), "-quiet"]);
    if ask_for_certificate {
        cmd.args(["-Verify", "1", "-CAfile", &pki.path("c.pem")]);
    }
    cmd.stdin(std::process::Stdio::piped()).stdout(std::process::Stdio::null()).stderr(std::process::Stdio::null());
    let child = cmd.spawn().unwrap();
    for _ in 0..100 {
        if std::net::TcpStream::connect(("127.0.0.1", port)).is_ok() {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(50));
    }
    TlsServer { child, port }
}

#[test]
fn the_tls_probe_tells_a_server_that_wants_a_certificate_from_one_that_does_not() {
    let Some(pki) = Pki::new("localhost", 5, None) else { return };
    let wanting = tls_server(&pki, true);
    assert_eq!(clientcert::probe("127.0.0.1", wanting.port, std::time::Duration::from_secs(5)), clientcert::Probe::Required);
    drop(wanting);
    let plain = tls_server(&pki, false);
    assert_eq!(clientcert::probe("127.0.0.1", plain.port, std::time::Duration::from_secs(5)), clientcert::Probe::NotRequired);
    drop(plain);
    // Nothing listening: not a verdict.
    let closed = std::net::TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap().port();
    assert_eq!(clientcert::probe("127.0.0.1", closed, std::time::Duration::from_secs(2)), clientcert::Probe::Unknown);
}

#[tokio::test]
async fn an_auth_failure_against_a_server_that_wants_a_certificate_becomes_client_cert_required() {
    let Some(pki) = Pki::new("localhost", 5, None) else { return };
    let server = tls_server(&pki, true);
    let url = format!("https://127.0.0.1:{}/repos/x", server.port);
    let text = format!("svn: E170013: Unable to connect to a repository at URL '{url}'\nsvn: E215004: No more credentials or we tried too many times.\nAuthentication failed\n");
    let error = crate::svn::net::to_command_error(crate::svn::executor::SvnError::CommandFailed(text.clone()), Some(&url)).await;
    assert_eq!(error.kind, ErrorKind::ClientCertRequired);
    assert_eq!(serde_json::to_value(&error).unwrap()["server"], format!("https://127.0.0.1:{}", server.port));
    drop(server);
    // A server that does not ask keeps the plain authentication error.
    let plain = tls_server(&pki, false);
    let url = format!("https://127.0.0.1:{}/repos/x", plain.port);
    let error = crate::svn::net::to_command_error(crate::svn::executor::SvnError::CommandFailed(text), Some(&url)).await;
    assert_eq!(error.kind, ErrorKind::AuthRequired);
}

#[tokio::test]
async fn a_refused_certificate_is_told_from_a_missing_one() {
    let mut session = NetSession::none();
    session.client_cert_server = Some("https://svn-sec.yunhe-tech.cn:443".into());
    let text = "svn: E170013: Unable to connect to a repository at URL 'https://svn-sec.yunhe-tech.cn/r'\nsvn: E120171: Error running context: An unknown error occurred (sslv3 alert certificate expired)\n";
    let error = crate::svn::net::to_command_error_in(crate::svn::executor::SvnError::CommandFailed(text.into()), Some("https://svn-sec.yunhe-tech.cn/r"), Some(&session)).await;
    assert_eq!(error.kind, ErrorKind::ClientCertRejected);
    let json = serde_json::to_value(&error).unwrap();
    assert_eq!((json["reject_reason"].as_str(), json["cert_expired"].as_bool()), (Some("expired"), Some(true)));
    assert_eq!(json["server"], "https://svn-sec.yunhe-tech.cn:443");
}

// ---- C: svn+ssh ------------------------------------------------------------------------------------------

#[cfg(unix)]
mod ssh {
    use super::*;
    use std::os::unix::fs::PermissionsExt;

    fn script(dir: &Path, name: &str, body: &str) -> String {
        let file = dir.join(name);
        std::fs::write(&file, format!("#!/bin/sh\n{body}\n")).unwrap();
        std::fs::set_permissions(&file, std::fs::Permissions::from_mode(0o755)).unwrap();
        file.to_string_lossy().into_owned()
    }

    fn program(path: &str) -> SshProgram {
        SshProgram { kind: "openssh".into(), path: Some(path.into()) }
    }

    /// A temporary home with the real `ssh-keygen`, a fake `ssh-keyscan` that shows `key_line`, and a
    /// fake `ssh-add` that knows no keys.
    fn tools(home: &Path, key_line: &str) -> SshTools {
        let bin = home.join("bin");
        std::fs::create_dir_all(&bin).unwrap();
        let keyscan = script(&bin, "ssh-keyscan", &format!("echo '# scanning'\necho '{key_line}'"));
        let ssh_add = script(&bin, "ssh-add", "echo 'The agent has no identities.' >&2\nexit 1");
        SshTools { home: home.to_path_buf(), keyscan, keygen: "ssh-keygen".into(), ssh_add }
    }

    fn host_key(dir: &Path, name: &str) -> (String, String) {
        let file = dir.join(name);
        run("ssh-keygen", &["-q", "-t", "ed25519", "-N", "", "-f", file.to_str().unwrap()], dir);
        let public = std::fs::read_to_string(format!("{}.pub", file.display())).unwrap();
        let mut parts = public.split_whitespace();
        let (kind, blob) = (parts.next().unwrap().to_string(), parts.next().unwrap().to_string());
        let shown = run("ssh-keygen", &["-lf", file.to_str().unwrap()], dir);
        let sha = shown.split_whitespace().find(|w| w.starts_with("SHA256:")).unwrap().trim_start_matches("SHA256:").to_string();
        (format!("{kind} {blob}"), sha)
    }

    const URL: &str = "svn+ssh://lin@svn.yunhe-tech.cn/repos/risk";

    #[tokio::test]
    async fn the_connection_test_reaches_svnserve_or_says_why_not() {
        let dir = tmp();
        let tools = tools(dir.path(), "svn.yunhe-tech.cn ssh-ed25519 AAAA");
        let ok = script(
            dir.path(),
            "ssh-ok",
            "echo 'debug1: Offering public key: /h/.ssh/id_ed25519 ED25519 SHA256:abc' >&2\necho 'debug1: Server accepts key: /h/.ssh/id_ed25519 ED25519 SHA256:abc' >&2\necho '( success ( 2 2 ( ) ( edit-pipeline svndiff1 ) ) )'\nsleep 1",
        );
        let result = sshconn::test(URL, &program(&ok), &tools).await.unwrap();
        assert!(result.ok);
        assert_eq!((result.host.as_str(), result.user.as_deref()), ("svn.yunhe-tech.cn", Some("lin")));
        assert_eq!(result.key_used.as_deref(), Some("/h/.ssh/id_ed25519 ED25519 SHA256:abc"));
        assert_eq!(result.keys_tried.len(), 1);
        assert!(result.command.contains("BatchMode=yes") && result.command.contains("svnserve -t") && result.command.contains("-l lin"), "{}", result.command);

        let unreachable = script(dir.path(), "ssh-down", "echo 'ssh: connect to host svn.yunhe-tech.cn port 22: Connection refused' >&2\nexit 255");
        let error = sshconn::test(URL, &program(&unreachable), &tools).await.unwrap_err();
        assert_eq!(error.kind, ErrorKind::SshUnreachable);

        let odd = script(dir.path(), "ssh-odd", "echo 'something nobody expected' >&2\nexit 1");
        let error = sshconn::test(URL, &program(&odd), &tools).await.unwrap_err();
        assert_eq!(error.kind, ErrorKind::Other);
        assert_eq!(error.message, "something nobody expected");
        assert_eq!(sshconn::test("https://x/y", &program(&odd), &tools).await.unwrap_err().kind, ErrorKind::InvalidValue);
        let missing = SshProgram { kind: "openssh".into(), path: Some("/nonexistent/ssh".into()) };
        assert_eq!(sshconn::test(URL, &missing, &tools).await.unwrap_err().kind, ErrorKind::ToolNotFound);
    }

    #[tokio::test]
    async fn an_unknown_host_comes_with_its_fingerprint_and_is_trusted_only_when_it_matches() {
        if !have("ssh-keygen") {
            return;
        }
        let dir = tmp();
        let (line, sha) = host_key(dir.path(), "hostkey");
        let tools = tools(dir.path(), &format!("svn.yunhe-tech.cn {line}"));
        let unknown = script(dir.path(), "ssh-unknown", "echo 'Host key verification failed.' >&2\nexit 255");
        let error = sshconn::test(URL, &program(&unknown), &tools).await.unwrap_err();
        assert_eq!(error.kind, ErrorKind::SshHostUnknown);
        let json = serde_json::to_value(&error).unwrap();
        assert_eq!(json["fingerprint"]["sha256"], sha);
        assert_eq!(json["fingerprint"]["algo"], "ED25519");
        assert_eq!(json["ssh_host"], "svn.yunhe-tech.cn");
        assert!(json["ssh_output"].as_str().unwrap().contains("Host key verification failed"));
        assert!(!tools.known_hosts().exists(), "testing writes nothing");

        // A fingerprint the user did not confirm (any other) writes nothing and says the key differs.
        let other = host_key(dir.path(), "other").1;
        let refused = sshconn::trust_host(&tools, "svn.yunhe-tech.cn", None, &format!("SHA256:{other}")).await.unwrap_err();
        assert_eq!(refused.kind, ErrorKind::SshHostChanged);
        assert!(!tools.known_hosts().exists());
        assert_eq!(sshconn::trust_host(&tools, "svn.yunhe-tech.cn", None, "").await.unwrap_err().kind, ErrorKind::InvalidValue);

        // The matching one is written, once, with private permissions.
        let trusted = sshconn::trust_host(&tools, "svn.yunhe-tech.cn", None, &format!("SHA256:{sha}")).await.unwrap();
        assert_eq!((trusted.state, trusted.fingerprint.sha256.as_str()), ("trusted", sha.as_str()));
        let known = std::fs::read_to_string(tools.known_hosts()).unwrap();
        assert_eq!(known.trim(), format!("svn.yunhe-tech.cn {line}"));
        assert_eq!(std::fs::metadata(tools.known_hosts()).unwrap().permissions().mode() & 0o777, 0o600);
        assert_eq!(std::fs::metadata(tools.known_hosts().parent().unwrap()).unwrap().permissions().mode() & 0o777, 0o700);
        let again = sshconn::trust_host(&tools, "svn.yunhe-tech.cn", None, &sha).await.unwrap();
        assert_eq!(again.state, "already_trusted");
        assert_eq!(std::fs::read_to_string(tools.known_hosts()).unwrap(), known);
        // A host that is known with another key is never overwritten.
        let (_, new_sha) = host_key(dir.path(), "newer");
        let changed = sshconn::trust_host(&tools, "svn.yunhe-tech.cn", None, &new_sha).await.unwrap_err();
        assert_eq!(changed.kind, ErrorKind::SshHostChanged);
        assert_eq!(std::fs::read_to_string(tools.known_hosts()).unwrap(), known);
    }

    #[tokio::test]
    async fn a_changed_host_key_shows_both_fingerprints_and_the_command() {
        if !have("ssh-keygen") {
            return;
        }
        let dir = tmp();
        let (old_line, old_sha) = host_key(dir.path(), "old");
        let (new_line, new_sha) = host_key(dir.path(), "new");
        let tools = tools(dir.path(), &format!("svn.yunhe-tech.cn {new_line}"));
        std::fs::create_dir_all(dir.path().join(".ssh")).unwrap();
        std::fs::write(tools.known_hosts(), format!("svn.yunhe-tech.cn {old_line}\n")).unwrap();
        let text = format!("@@@ WARNING: REMOTE HOST IDENTIFICATION HAS CHANGED! @@@\nThe fingerprint for the ED25519 key sent by the remote host is\nSHA256:{new_sha}.\nOffending ED25519 key in {}:1\nHost key verification failed.\n", tools.known_hosts().display());
        let changed = script(dir.path(), "ssh-changed", &format!("cat >&2 <<'EOT'\n{text}EOT\nexit 255"));
        let error = sshconn::test(URL, &program(&changed), &tools).await.unwrap_err();
        assert_eq!(error.kind, ErrorKind::SshHostChanged);
        let json = serde_json::to_value(&error).unwrap();
        assert_eq!(json["fingerprint"]["sha256"], new_sha);
        assert_eq!(json["old_fingerprint"]["sha256"], old_sha);
        assert_eq!(json["fix_command"], "ssh-keygen -R svn.yunhe-tech.cn");
        assert!(json["path"].as_str().unwrap().ends_with("known_hosts:1"));
        // Trusting is refused whatever fingerprint comes with it, and the file stays.
        let before = std::fs::read_to_string(tools.known_hosts()).unwrap();
        assert!(sshconn::trust_host(&tools, "svn.yunhe-tech.cn", None, &new_sha).await.is_err());
        assert_eq!(std::fs::read_to_string(tools.known_hosts()).unwrap(), before);
    }

    #[tokio::test]
    async fn a_refused_login_is_no_key_a_locked_key_or_a_rejected_key() {
        if !have("ssh-keygen") {
            return;
        }
        let dir = tmp();
        let tools = tools(dir.path(), "x ssh-ed25519 AAAA");
        let denied = script(dir.path(), "ssh-denied", "echo 'lin@svn.yunhe-tech.cn: Permission denied (publickey).' >&2\nexit 255");
        // No key at all.
        let error = sshconn::test(URL, &program(&denied), &tools).await.unwrap_err();
        assert_eq!(error.kind, ErrorKind::SshNoKey);
        assert_eq!(serde_json::to_value(&error).unwrap().get("key_files"), None);
        // A key with a passphrase, and ssh-agent without it.
        let ssh_dir = dir.path().join(".ssh");
        std::fs::create_dir_all(&ssh_dir).unwrap();
        run("ssh-keygen", &["-q", "-t", "ed25519", "-N", "hunter2", "-f", ssh_dir.join("id_ed25519").to_str().unwrap()], dir.path());
        let error = sshconn::test(URL, &program(&denied), &tools).await.unwrap_err();
        assert_eq!(error.kind, ErrorKind::SshKeyLocked);
        assert_eq!(serde_json::to_value(&error).unwrap()["key_files"].as_array().unwrap().len(), 1);
        // A key without one that the server still does not take.
        std::fs::remove_file(ssh_dir.join("id_ed25519")).unwrap();
        run("ssh-keygen", &["-q", "-t", "ed25519", "-N", "", "-f", ssh_dir.join("id_ed25519").to_str().unwrap()], dir.path());
        let error = sshconn::test(URL, &program(&denied), &tools).await.unwrap_err();
        assert_eq!(error.kind, ErrorKind::SshAuthFailed);
    }

    #[tokio::test]
    async fn svn_runs_the_chosen_program_and_its_failure_text_is_classified() {
        if !tools_available() {
            return;
        }
        let dir = tmp();
        let fake = script(dir.path(), "ssh-unknown", "echo 'Host key verification failed.' >&2\nexit 255");
        let cfg = tmp();
        std::fs::write(
            cfg.path().join("settings.json"),
            serde_json::json!({ "ssh_program": { "kind": "custom", "path": fake } }).to_string(),
        )
        .unwrap();
        let mut session = NetSession::none();
        crate::access::decorate_session(&mut session, cfg.path(), "svn+ssh://lin@svn.yunhe-tech.cn/repos/risk");
        let at = session.args.iter().position(|a| a == "--config-option").expect("tunnel option");
        assert_eq!(session.args[at + 1], format!("config:tunnels:ssh={fake}"));
        // Other addresses get no tunnel option.
        let mut plain = NetSession::none();
        crate::access::decorate_session(&mut plain, cfg.path(), "https://svn.example.cn/r");
        assert!(plain.args.is_empty());

        let args = session.build(&["info", "--xml"], &["svn+ssh://lin@svn.yunhe-tech.cn/repos/risk"]);
        let error = CommandError::from(session.run(&args, None).await.unwrap_err());
        assert_eq!(error.kind, ErrorKind::SshHostUnknown, "{error:?}");
        let json = serde_json::to_value(&error).unwrap();
        assert_eq!((json["ssh_host"].as_str(), json["ssh_user"].as_str()), (Some("svn.yunhe-tech.cn"), Some("lin")));
    }
}

// ---- D: history cache and search --------------------------------------------------------------------------------

/// A repository with 12 revisions by two authors, files under /trunk and /branches/x.
fn history_repo(fx: &Fixture) -> String {
    let wc = fx.checkout("wc");
    let w = Path::new(&wc);
    let commit = |user: &str, message: &str, files: &[(&str, &str)]| {
        for (file, content) in files {
            let full = w.join(file);
            std::fs::create_dir_all(full.parent().unwrap()).unwrap();
            let existed = full.exists();
            std::fs::write(&full, content).unwrap();
            if !existed {
                svn(&["add", "--parents", file], w);
            }
        }
        svn(&["commit", "--username", user, "-m", message], w);
    };
    commit("alice", "初始化项目结构", &[("trunk/README.md", "r\n")]);
    commit("bob", "新增电子发票导出 OPS-101", &[("trunk/billing/invoice.py", "1\n")]);
    commit("alice", "fix: rounding in settlement", &[("trunk/billing/settle.py", "1\n")]);
    commit("bob", "branch work", &[("branches/x/note.txt", "n\n")]);
    commit("alice", "更新文档", &[("trunk/README.md", "r2\n")]);
    commit("bob", "invoice: handle 空发票 OPS-102", &[("trunk/billing/invoice.py", "2\n")]);
    commit("alice", "branch only again", &[("branches/x/note.txt", "n2\n")]);
    commit("bob", "清理", &[("trunk/billing/settle.py", "2\n")]);
    commit("alice", "Settlement report", &[("trunk/report.txt", "x\n")]);
    commit("bob", "bump", &[("trunk/VERSION", "1\n")]);
    commit("alice", "bump again", &[("trunk/VERSION", "2\n")]);
    commit("bob", "last one OPS-103", &[("trunk/VERSION", "3\n")]);
    svn(&["update"], w);
    wc
}

async fn repo_ref(wc: &str) -> RepoRef {
    let info = ops::info(wc).await.unwrap();
    RepoRef { uuid: info.uuid, root: info.repository_root, url: info.url }
}

fn spec(query: &str) -> SearchSpec {
    SearchSpec { query: query.into(), fields: Fields::parse(&[]).unwrap(), range: Range::default(), limit: 50, offset: 0, scope: None }
}

fn revs(found: &history::CacheSearch) -> Vec<u64> {
    found.hits.iter().map(|h| h.entry.revision).collect()
}

#[tokio::test]
async fn the_cache_fills_in_batches_stops_on_cancel_resumes_and_updates_incrementally() {
    if !tools_available() {
        return;
    }
    let fx = Fixture::new();
    let wc = history_repo(&fx);
    let repo = repo_ref(&wc).await;
    let cfg = fx.env.config_dir.clone();
    let file = history::cache_file(&cfg, &repo.uuid).unwrap();
    assert_eq!(history::status_of_file(&file, &repo.uuid).state, "none");

    // Stop after the first batch of 5.
    let cancel = history::cancel_handle();
    let mut seen = Vec::new();
    let stopped = history::sync(&cfg, &repo, 12, &none(), SyncOptions { mode: SyncMode::Fill, batch: 5 }, &cancel, |p| {
        seen.push(p.done);
        if p.done == 5 {
            cancel.request_stop();
        }
    })
    .await;
    assert!(matches!(stopped, Err(crate::svn::SvnError::Cancelled)), "{stopped:?}");
    assert_eq!(seen, [0, 5]);
    let partial = history::status_of_file(&file, &repo.uuid);
    assert_eq!((partial.state.as_str(), partial.last_rev, partial.revision_count, partial.head_rev), ("partial", 5, 5, 12));
    assert!(!partial.building, "the guard is released");

    // Resume where it stopped: only revisions 6 to 12 are fetched.
    let cancel = history::cancel_handle();
    let mut seen = Vec::new();
    let done = history::sync(&cfg, &repo, 12, &none(), SyncOptions { mode: SyncMode::Fill, batch: 5 }, &cancel, |p| seen.push(p.done)).await.unwrap();
    assert_eq!(seen, [5, 10, 12]);
    assert_eq!((done.state.as_str(), done.last_rev, done.revision_count), ("complete", 12, 12));
    assert!(done.size_bytes > 0 && done.updated_at.is_some());
    assert_eq!(done.root, repo.root);

    // A new commit: the update fetches only it.
    std::fs::write(Path::new(&wc).join("trunk/new.txt"), "n\n").unwrap();
    svn(&["add", "trunk/new.txt"], Path::new(&wc));
    svn(&["commit", "--username", "carol", "-m", "新的一版 OPS-104"], Path::new(&wc));
    let cancel = history::cancel_handle();
    let mut seen = Vec::new();
    let updated = history::sync(&cfg, &repo, 13, &none(), SyncOptions { mode: SyncMode::Fill, batch: 500 }, &cancel, |p| seen.push(p.done)).await.unwrap();
    assert_eq!(seen, [12, 13]);
    assert_eq!((updated.last_rev, updated.revision_count), (13, 13));
    // Nothing new: nothing fetched.
    let mut seen = Vec::new();
    history::sync(&cfg, &repo, 13, &none(), SyncOptions { mode: SyncMode::Fill, batch: 500 }, &history::cancel_handle(), |p| seen.push(p.done)).await.unwrap();
    assert_eq!(seen, [13]);

    // Rebuild starts from nothing.
    let mut seen = Vec::new();
    let rebuilt = history::sync(&cfg, &repo, 13, &none(), SyncOptions { mode: SyncMode::Rebuild, batch: 500 }, &history::cancel_handle(), |p| seen.push(p.done)).await.unwrap();
    assert_eq!(seen, [0, 13]);
    assert_eq!(rebuilt.revision_count, 13);

    // The listing and clearing.
    assert_eq!(history::list_all(&cfg).len(), 1);
    assert_eq!(history::clear(&cfg, Some(&repo.uuid)).unwrap(), 1);
    assert_eq!(history::status_of_file(&file, &repo.uuid).state, "none");
    assert!(history::list_all(&cfg).is_empty());
    assert_eq!(history::clear(&cfg, None).unwrap(), 0);
}

async fn filled(fx: &Fixture, wc: &str) -> (RepoRef, PathBuf) {
    let repo = repo_ref(wc).await;
    let cfg = fx.env.config_dir.clone();
    history::sync(&cfg, &repo, 12, &none(), SyncOptions { mode: SyncMode::Fill, batch: 500 }, &history::cancel_handle(), |_| {}).await.unwrap();
    (repo, cfg)
}

#[tokio::test]
async fn cache_search_covers_message_author_path_and_revision() {
    if !tools_available() {
        return;
    }
    let fx = Fixture::new();
    let wc = history_repo(&fx);
    let (repo, cfg) = filled(&fx, &wc).await;
    let find = |s: &SearchSpec| history::search_cache(&cfg, &repo.uuid, s).unwrap();

    // Message, case-insensitive, Chinese, newest first.
    let by_message = find(&spec("settlement"));
    assert_eq!(revs(&by_message), [9, 3]);
    assert_eq!(by_message.total, 2);
    assert_eq!(by_message.hits[0].matched, ["message"]);
    assert_eq!(revs(&find(&spec("电子发票"))), [2]);
    assert_eq!(revs(&find(&spec("OPS-10"))), [12, 6, 2]);
    // Author.
    assert_eq!(revs(&find(&spec("alice"))), [11, 9, 7, 5, 3, 1]);
    assert_eq!(find(&spec("ALICE")).hits[0].matched, ["author"]);
    // Path: a name, with the matching paths named.
    let by_path = find(&spec("settle.py"));
    assert_eq!(revs(&by_path), [8, 3]);
    assert_eq!(by_path.hits[0].matched, ["path"]);
    assert_eq!(by_path.hits[0].matched_paths, ["/trunk/billing/settle.py"]);
    // Message and path at once ("invoice" is in a message and in paths).
    let both = find(&spec("invoice"));
    assert_eq!(revs(&both), [6, 2]);
    assert_eq!(both.hits[0].matched, ["message", "path"]);
    // Revision numbers: bare and with r. Revision 5 is not in any text.
    for q in ["5", "r5", "R5"] {
        let found = find(&spec(q));
        assert_eq!(revs(&found), [5], "{q}");
        assert_eq!(found.hits[0].matched, ["revision"]);
    }
    // A field list narrows the search.
    let mut only_author = spec("bob");
    only_author.fields = Fields::parse(&["author".to_string()]).unwrap();
    assert_eq!(revs(&find(&only_author)), [12, 10, 8, 6, 4, 2]);
    let mut only_path = spec("bob");
    only_path.fields = Fields::parse(&["path".to_string()]).unwrap();
    assert!(find(&only_path).hits.is_empty());
    assert_eq!(Fields::parse(&["nope".to_string()]).unwrap_err().kind, ErrorKind::InvalidValue);
    assert_eq!(history::check_query("  ").unwrap_err().kind, ErrorKind::InvalidValue);
    // Nothing found.
    assert_eq!(find(&spec("没有这个词")).total, 0);
    // The entry carries what the list shows.
    let one = &find(&spec("初始化")).hits[0].entry;
    assert_eq!((one.revision, one.author.as_str()), (1, "alice"));
    assert!(one.date.starts_with("20") && one.changed_paths.iter().any(|p| p.path == "/trunk/README.md" && p.action == "A"));
}

#[tokio::test]
async fn cache_search_pages_ranges_and_scopes() {
    if !tools_available() {
        return;
    }
    let fx = Fixture::new();
    let wc = history_repo(&fx);
    let (repo, cfg) = filled(&fx, &wc).await;
    let find = |s: &SearchSpec| history::search_cache(&cfg, &repo.uuid, s).unwrap();

    // Paging: bob has 6 revisions.
    let mut page = spec("bob");
    page.fields = Fields::parse(&["author".to_string()]).unwrap();
    page.limit = 4;
    let first = find(&page);
    assert_eq!((revs(&first), first.total), (vec![12, 10, 8, 6], 6));
    page.offset = 4;
    assert_eq!(revs(&find(&page)), [4, 2]);

    // Range: from revision 8 on; what the range cuts off is counted.
    let mut ranged = spec("bob");
    ranged.fields = Fields::parse(&["author".to_string()]).unwrap();
    ranged.range = Range { from_rev: Some(8), ..Range::default() };
    let r = find(&ranged);
    assert_eq!((revs(&r), r.total, r.outside_range), (vec![12, 10, 8], 3, 3));
    ranged.range = Range { from_rev: Some(3), to_rev: Some(8), ..Range::default() };
    assert_eq!(revs(&find(&ranged)), [8, 6, 4]);
    // Dates: everything is from today.
    ranged.range = Range { since_days: Some(30), ..Range::default() };
    let r = find(&ranged);
    assert_eq!((r.total, r.outside_range), (6, 0));
    ranged.range = Range { to_date: Some("2020-01-01".into()), ..Range::default() };
    let r = find(&ranged);
    assert_eq!((r.total, r.outside_range), (0, 6));
    ranged.range = Range { from_date: Some("nonsense".into()), ..Range::default() };
    assert_eq!(history::search_cache(&cfg, &repo.uuid, &ranged).unwrap_err().kind, ErrorKind::InvalidValue);

    // Scope: /trunk leaves out the branch-only revisions 4 and 7; the whole repository has them.
    let mut scoped = spec("branch");
    scoped.scope = Some("/trunk".into());
    assert!(find(&scoped).hits.is_empty());
    scoped.scope = Some("/branches/x".into());
    assert_eq!(revs(&find(&scoped)), [7, 4]);
    scoped.scope = None;
    assert_eq!(revs(&find(&scoped)), [7, 4]);
    // "/trunk/billing" sees its own files only; a path that is a parent of a changed one counts.
    let mut sub = spec("settle");
    sub.scope = Some("/trunk/billing".into());
    assert_eq!(revs(&find(&sub)), [8, 3]);
    let mut other = spec("bump");
    other.scope = Some("/trunk/billing".into());
    assert!(find(&other).hits.is_empty());
    let mut parent = spec("初始化");
    parent.scope = Some("/trunk/billing".into());
    assert!(find(&parent).hits.is_empty(), "rev 1 created /trunk, which only made room for billing");
    assert_eq!(history::search_cache(&cfg, "not-there-0000", &spec("x")).unwrap_err().kind, ErrorKind::NotFound);
    assert_eq!(history::cache_file(&cfg, "../evil").unwrap_err().kind, ErrorKind::Other);
}

#[tokio::test]
async fn server_search_streams_stops_when_the_page_is_full_and_filters_the_same_way() {
    if !tools_available() {
        return;
    }
    let fx = Fixture::new();
    let wc = history_repo(&fx);
    let repo = repo_ref(&wc).await;
    let session = none();
    let fields = Fields::parse(&[]).unwrap();

    // Everything matching, a page of 2 out of 3: it stops early.
    let mut batches = Vec::new();
    let mut s = spec("OPS-10");
    s.limit = 2;
    let cancel = register_cancel_for_test();
    let page = history::search_server(&session, &repo.root, &s, &cancel, |b| batches.push(b)).await.unwrap();
    assert_eq!(page.hits.iter().map(|h| h.entry.revision).collect::<Vec<_>>(), [12, 6]);
    assert!(!page.complete);
    assert_eq!(page.found, 2);
    assert!(page.scanned_rev >= 6, "stopped at the page, not at the end: {page:?}");
    assert!(batches.iter().all(|b| b.scanned_rev >= 6));
    // Next page.
    s.offset = 2;
    let rest = history::search_server(&session, &repo.root, &s, &register_cancel_for_test(), |_| {}).await.unwrap();
    assert_eq!(rest.hits.iter().map(|h| h.entry.revision).collect::<Vec<_>>(), [2]);
    assert!(rest.complete);
    assert_eq!(rest.scanned, 12);

    // The same answers as the cache for each field, and an unmatched query looks at everything.
    let all = |q: &str| SearchSpec { query: q.into(), fields, range: Range::default(), limit: 50, offset: 0, scope: None };
    for (q, expected) in [("settlement", vec![9u64, 3]), ("bob", vec![12, 10, 8, 6, 4, 2]), ("settle.py", vec![8, 3]), ("r5", vec![5]), ("nothing like this", vec![])] {
        let found = history::search_server(&session, &repo.root, &all(q), &register_cancel_for_test(), |_| {}).await.unwrap();
        assert_eq!(found.hits.iter().map(|h| h.entry.revision).collect::<Vec<_>>(), expected, "{q}");
        assert!(found.complete && found.scanned == 12);
    }
    // A revision range: only 4 to 8 are looked at.
    let mut ranged = all("bob");
    ranged.range = Range { from_rev: Some(4), to_rev: Some(8), ..Range::default() };
    let found = history::search_server(&session, &repo.root, &ranged, &register_cancel_for_test(), |_| {}).await.unwrap();
    assert_eq!(found.hits.iter().map(|h| h.entry.revision).collect::<Vec<_>>(), [8, 6, 4]);
    assert_eq!(found.scanned, 5);
    // A date range that ended long ago: stops at the first revision, none match.
    let mut old = all("bob");
    old.range = Range { to_date: Some("2020-01-01".into()), ..Range::default() };
    assert!(history::search_server(&session, &repo.root, &old, &register_cancel_for_test(), |_| {}).await.unwrap().hits.is_empty());
    // A bad address is svn's error.
    let bad = history::search_server(&session, &format!("{}/nope", repo.root), &all("x"), &register_cancel_for_test(), |_| {}).await;
    assert!(bad.is_err());
}

fn register_cancel_for_test() -> crate::svn::executor::CancelHandle {
    crate::svn::executor::register_cancel("history_search_test")
}

#[tokio::test]
async fn history_search_uses_the_server_first_and_the_cache_once_it_is_complete() {
    if !tools_available() {
        return;
    }
    let fx = Fixture::new();
    let wc = history_repo(&fx);
    let (ctx, mut rx) = Ctx::for_test(fx.env.config_dir.clone());
    let request = |query: &str, scope: Option<&str>| crate::access::cmds::SearchRequest {
        path: wc.clone(),
        query: query.into(),
        fields: vec![],
        range: Range::default(),
        limit: 50,
        offset: 0,
        scope: scope.map(str::to_string),
        search_id: Some("s1".into()),
        credentials: None,
    };
    let from_server = crate::access::cmds::history_search(&ctx, request("settlement", None)).await.unwrap();
    assert_eq!(from_server.source, "server");
    assert_eq!(from_server.cache.state, "none");
    assert_eq!(from_server.hits.iter().map(|h| h.entry.revision).collect::<Vec<_>>(), [9, 3]);
    assert!(from_server.complete && from_server.total.is_none());
    // Streamed hits arrive as events carrying the id the caller gave.
    let mut streamed = 0;
    while let Ok(line) = rx.try_recv() {
        let v: serde_json::Value = serde_json::from_str(&line).unwrap();
        if v["event"] == "history-search-batch" {
            assert_eq!(v["payload"]["search_id"], "s1");
            streamed += v["payload"]["hits"].as_array().unwrap().len();
        }
    }
    assert_eq!(streamed, 2);

    let status = crate::access::cmds::history_cache_status(&ctx, wc.clone()).await.unwrap();
    assert_eq!(status.state, "none");
    let built = crate::access::cmds::history_cache_fill(&ctx, wc.clone(), None, SyncMode::Fill).await.unwrap();
    assert_eq!((built.state.as_str(), built.revision_count), ("complete", 12));
    let mut progress = 0;
    while let Ok(line) = rx.try_recv() {
        let v: serde_json::Value = serde_json::from_str(&line).unwrap();
        if v["event"] == "history-cache-progress" {
            assert_eq!(v["payload"]["total"], 12);
            progress += 1;
        }
    }
    assert!(progress >= 2);

    let from_cache = crate::access::cmds::history_search(&ctx, request("settlement", None)).await.unwrap();
    assert_eq!(from_cache.source, "cache");
    assert_eq!(from_cache.total, Some(2));
    assert_eq!(from_cache.hits.iter().map(|h| h.entry.revision).collect::<Vec<_>>(), [9, 3]);
    assert_eq!(from_cache.revision_query, None);
    assert_eq!(crate::access::cmds::history_search(&ctx, request("r5", Some("repo"))).await.unwrap().revision_query, Some(5));
    // Scope: the working copy is the repository root here, so "path" and "repo" agree.
    assert_eq!(crate::access::cmds::history_search(&ctx, request("branch", Some("path"))).await.unwrap().total, Some(2));
    assert_eq!(crate::access::cmds::history_search(&ctx, request("x", Some("everything"))).await.unwrap_err().kind, ErrorKind::InvalidValue);
    assert_eq!(crate::access::cmds::history_search(&ctx, request("  ", None)).await.unwrap_err().kind, ErrorKind::InvalidValue);

    assert_eq!(crate::access::cmds::history_cache_list(&ctx).len(), 1);
    assert_eq!(crate::access::cmds::history_cache_clear(&ctx, Some(wc.clone()), None).await.unwrap(), 1);
    assert_eq!(crate::access::cmds::history_cache_status(&ctx, wc.clone()).await.unwrap().state, "none");
    assert_eq!(crate::access::cmds::history_search(&ctx, request("settlement", None)).await.unwrap().source, "server");
}

#[test]
fn revision_queries_are_numbers_with_an_optional_r() {
    assert_eq!(history::revision_query("4790"), Some(4790));
    assert_eq!(history::revision_query(" r4790 "), Some(4790));
    assert_eq!(history::revision_query("R12"), Some(12));
    assert_eq!(history::revision_query("r"), None);
    assert_eq!(history::revision_query("12a"), None);
    assert_eq!(history::revision_query("settle"), None);
}

#[test]
fn the_path_of_a_working_copy_in_the_repository() {
    let repo = RepoRef { uuid: "u".into(), root: "https://h/svn/x".into(), url: "https://h/svn/x/trunk/%E4%B8%AD%E6%96%87".into() };
    assert_eq!(repo.path_in_repo(), "/trunk/中文");
    let root = RepoRef { uuid: "u".into(), root: "https://h/svn/x".into(), url: "https://h/svn/x".into() };
    assert_eq!(root.path_in_repo(), "/");
}

// ---- E: issue tracker links ---------------------------------------------------------------------------------------

#[tokio::test]
async fn issue_rules_come_from_the_nearest_folder_with_the_properties() {
    if !tools_available() {
        return;
    }
    let fx = Fixture::new();
    let wc = fx.seeded("wc", &[("trunk/billing/a.txt", "a\n"), ("trunk/ops/b.txt", "b\n")]);
    let w = Path::new(&wc);
    svn(&["propset", "bugtraq:url", "https://jira.yunhe-tech.cn/browse/%BUGID%", "trunk"], w);
    svn(&["propset", "bugtraq:logregex", "\\b(SETTLE-\\d+)\\b", "trunk"], w);
    svn(&["propset", "bugtraq:warnifnoissue", "true", "trunk"], w);
    svn(&["propset", "bugtraq:url", "https://ops.example.cn/t/%BUGID%", "trunk/ops"], w);
    svn(&["propset", "bugtraq:logregex", "OPS-\\d+\n\\d+", "trunk/ops"], w);
    svn(&["commit", "-m", "props"], w);

    let found = bugtraq::read_repo_rule(&format!("{wc}/trunk/billing")).await.unwrap().unwrap();
    assert_eq!(found.set_on, "trunk");
    assert_eq!(found.rule.url, "https://jira.yunhe-tech.cn/browse/%BUGID%");
    assert_eq!(found.rule.logregex, [r"\b(SETTLE-\d+)\b"]);
    assert!(found.rule.warn_if_no_issue);
    let nearer = bugtraq::read_repo_rule(&format!("{wc}/trunk/ops")).await.unwrap().unwrap();
    assert_eq!(nearer.set_on, "trunk/ops");
    assert_eq!(nearer.rule.logregex, ["OPS-\\d+", "\\d+"]);
    assert!(!nearer.rule.warn_if_no_issue);
    // The folder the properties are on, and the working copy root with none.
    assert_eq!(bugtraq::read_repo_rule(&format!("{wc}/trunk")).await.unwrap().unwrap().set_on, "trunk");
    assert!(bugtraq::read_repo_rule(&wc).await.unwrap().is_none());

    // Through the RPC, with matching.
    let (ctx, _rx) = Ctx::for_test(fx.env.config_dir.clone());
    let result = crate::access::cmds::bugtraq_rules(&ctx, format!("{wc}/trunk/billing")).await.unwrap();
    assert_eq!(result.source, "repo");
    let rule = result.rule.unwrap();
    let hits = bugtraq::find_matches("SETTLE-1279 修复", &rule).unwrap();
    assert_eq!((hits[0].id.as_str(), hits[0].url.as_str()), ("SETTLE-1279", "https://jira.yunhe-tech.cn/browse/SETTLE-1279"));
    assert_eq!(crate::access::cmds::bugtraq_rules(&ctx, wc.clone()).await.unwrap().source, "none");
}

#[tokio::test]
async fn a_manual_rule_is_kept_per_working_copy_and_the_repository_rule_wins() {
    if !tools_available() {
        return;
    }
    let fx = Fixture::new();
    let wc = fx.seeded("wc", &[("a.txt", "a\n")]);
    let (ctx, _rx) = Ctx::for_test(fx.env.config_dir.clone());
    let manual = ManualRule { format: "prefix".into(), prefix: Some("ops".into()), regex: None, url: "https://jira.yunhe-tech.cn/browse/%BUGID%".into() };
    let set = crate::access::cmds::bugtraq_manual_set(&ctx, wc.clone(), manual.clone()).unwrap();
    assert_eq!(set.source, "manual");
    let again = crate::access::cmds::bugtraq_rules(&ctx, wc.clone()).await.unwrap();
    assert_eq!((again.source, again.manual.as_ref()), ("manual", Some(&manual)));
    let hits = bugtraq::find_matches("OPS-2311 上线", again.rule.as_ref().unwrap()).unwrap();
    assert_eq!(hits[0].url, "https://jira.yunhe-tech.cn/browse/OPS-2311");
    // It is in the settings, per working copy root.
    let settings = crate::svn::store::load_settings(&fx.env.config_dir);
    assert_eq!(settings.bugtraq_manual.len(), 1);

    // Wrong rules are refused and nothing changes.
    let bad_regex = ManualRule { format: "custom".into(), prefix: None, regex: Some("(oops".into()), url: manual.url.clone() };
    let error = crate::access::cmds::bugtraq_manual_set(&ctx, wc.clone(), bad_regex).unwrap_err();
    assert_eq!(error.kind, ErrorKind::InvalidValue);
    assert!(error.message.starts_with("正则写得不对"));
    let no_id = ManualRule { url: "https://x/".into(), ..manual.clone() };
    assert_eq!(crate::access::cmds::bugtraq_manual_set(&ctx, wc.clone(), no_id).unwrap_err().kind, ErrorKind::InvalidValue);
    assert_eq!(crate::svn::store::load_settings(&fx.env.config_dir).bugtraq_manual.len(), 1);

    // A repository rule beats it.
    svn(&["propset", "bugtraq:url", "https://repo.example/%BUGID%", "."], Path::new(&wc));
    svn(&["propset", "bugtraq:logregex", "(R-\\d+)", "."], Path::new(&wc));
    let both = crate::access::cmds::bugtraq_rules(&ctx, wc.clone()).await.unwrap();
    assert_eq!(both.source, "repo");
    assert!(both.manual.is_some());

    crate::access::cmds::bugtraq_manual_remove(&ctx, wc.clone()).unwrap();
    assert!(crate::svn::store::load_settings(&fx.env.config_dir).bugtraq_manual.is_empty());
    // The checker the rule dialog uses.
    assert!(crate::access::cmds::bugtraq_validate(None, Some(manual)).is_ok());
    assert_eq!(crate::access::cmds::bugtraq_validate(None, None).unwrap_err().kind, ErrorKind::InvalidValue);
}

// ---- settings -------------------------------------------------------------------------------------------------------------

#[test]
fn the_ssh_program_is_part_of_the_settings_patch() {
    let cfg = tmp();
    let current = crate::svn::store::load_settings(cfg.path());
    assert_eq!(current.ssh_program, SshProgram::default());
    let patch = serde_json::json!({ "ssh_program": { "kind": "tortoiseplink", "path": "C:/Program Files/TortoiseSVN/bin/TortoisePlink.exe" } });
    let next = crate::svn::store::apply_settings_patch(&current, &patch).unwrap();
    crate::svn::store::save_settings(cfg.path(), &next).unwrap();
    let back = crate::svn::store::load_settings(cfg.path());
    assert_eq!(back.ssh_program.kind, "tortoiseplink");
    assert!(crate::svn::store::apply_settings_patch(&current, &serde_json::json!({ "ssh_program": { "kind": "rsh" } })).is_err());
    // Old settings files without the new fields still load.
    std::fs::write(cfg.path().join("settings.json"), r#"{"theme":"dark"}"#).unwrap();
    let old = crate::svn::store::load_settings(cfg.path());
    assert_eq!((old.theme.as_str(), old.ssh_program.kind.as_str(), old.bugtraq_manual.len()), ("dark", "system", 0));
}
