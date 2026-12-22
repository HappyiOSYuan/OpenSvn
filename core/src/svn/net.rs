// Networked svn commands: credentials, server-certificate trust and the extra
// error details (auth realm, certificate) the frontend needs. OpenSvn original code.

use std::path::Path;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use serde::Deserialize;

use super::error::{CertInfo, CommandError, ErrorKind};
use super::executor::{
    execute_svn, execute_svn_stream, execute_svn_stream_output, execute_svn_with_stdin, probe_interactive_stderr,
    CancelHandle, SvnError,
};
use super::store::{self, TrustedCert};

/// Failures `--trust-server-cert-failures` is allowed to accept once the user
/// has trusted a certificate.
const TRUST_FAILURES: &str = "unknown-ca,cn-mismatch,expired,not-yet-valid,other";
const FINGERPRINT_CACHE_TTL: Duration = Duration::from_secs(60);

#[derive(Debug, Clone, Deserialize)]
pub struct Credentials {
    pub username: String,
    #[serde(default)]
    pub password: String,
    #[serde(default = "default_remember")]
    pub remember: bool,
}

fn default_remember() -> bool {
    true
}

/// Extra svn arguments and stdin for one networked command.
#[derive(Debug, Clone, Default)]
pub struct NetSession {
    pub args: Vec<String>,
    pub stdin: Option<String>,
    /// A temporary svn configuration directory (client certificate, passphrase); deleted when the
    /// last copy of the session is dropped, so it lives exactly as long as the command.
    pub temp_config: Option<Arc<tempfile::TempDir>>,
    /// The server (`https://host:port`) whose client certificate this session hands to svn.
    pub client_cert_server: Option<String>,
}

impl NetSession {
    pub fn none() -> Self {
        NetSession::default()
    }

    pub fn from_credentials(credentials: Option<&Credentials>) -> Self {
        let mut session = NetSession::default();
        let Some(credentials) = credentials else { return session };
        if credentials.username.is_empty() {
            return session;
        }
        session.args.push("--username".into());
        session.args.push(credentials.username.clone());
        if !credentials.password.is_empty() {
            session.args.push("--password-from-stdin".into());
            session.stdin = Some(credentials.password.clone());
        }
        if !credentials.remember {
            session.args.push("--no-auth-cache".into());
        }
        session
    }

    /// `verb_args`, then this session's options, then `-- targets`.
    pub fn build(&self, verb_args: &[&str], targets: &[&str]) -> Vec<String> {
        let mut args: Vec<String> = verb_args.iter().map(|a| a.to_string()).collect();
        args.extend(self.args.iter().cloned());
        if !targets.is_empty() {
            args.push("--".into());
            args.extend(targets.iter().map(|t| t.to_string()));
        }
        args
    }

    pub async fn run(&self, args: &[String], path: Option<&str>) -> Result<String, SvnError> {
        let refs: Vec<&str> = args.iter().map(String::as_str).collect();
        match &self.stdin {
            Some(input) => execute_svn_with_stdin(&refs, path, input).await,
            None => execute_svn(&refs, path).await,
        }
    }

    pub async fn stream(
        &self,
        args: &[String],
        path: Option<&str>,
        cancel: Option<&CancelHandle>,
        on_line: impl FnMut(&str),
    ) -> Result<String, SvnError> {
        let refs: Vec<&str> = args.iter().map(String::as_str).collect();
        execute_svn_stream(&refs, path, self.stdin.as_deref(), cancel, on_line).await
    }

    /// [`Self::stream`] that also reports unfinished lines (`complete == false`).
    pub async fn stream_output(
        &self,
        args: &[String],
        path: Option<&str>,
        cancel: Option<&CancelHandle>,
        on_output: impl FnMut(&str, bool),
    ) -> Result<String, SvnError> {
        let refs: Vec<&str> = args.iter().map(String::as_str).collect();
        execute_svn_stream_output(&refs, path, self.stdin.as_deref(), cancel, on_output).await
    }
}

// ---- trust state -----------------------------------------------------------

/// Hosts trusted for this process only: host -> fingerprint.
static SESSION_TRUST: Mutex<Vec<(String, String)>> = Mutex::new(Vec::new());
/// Fingerprints seen recently: host -> (fingerprint, when).
static FINGERPRINTS: Mutex<Vec<(String, String, Instant)>> = Mutex::new(Vec::new());

fn same_fingerprint(a: &str, b: &str) -> bool {
    let norm = |s: &str| s.chars().filter(|c| c.is_ascii_hexdigit()).collect::<String>().to_ascii_lowercase();
    !a.is_empty() && norm(a) == norm(b)
}

/// Trust `fingerprint` for `host`: this process only, or also on disk.
pub fn trust_cert(
    config_dir: Option<&Path>,
    host: &str,
    fingerprint: &str,
    permanent: bool,
) -> Result<(), String> {
    let host = host.trim().to_ascii_lowercase();
    if host.is_empty() || fingerprint.trim().is_empty() {
        return Err(tr!("主机或证书指纹不能为空"));
    }
    if let Ok(mut list) = SESSION_TRUST.lock() {
        list.retain(|(h, _)| *h != host);
        list.push((host.clone(), fingerprint.trim().to_string()));
    }
    if permanent {
        let dir = config_dir.ok_or(tr!("无法确定配置目录"))?;
        store::add_trusted_cert(dir, &host, fingerprint.trim())?;
    }
    Ok(())
}

/// Is `fingerprint` (what the server presents now) trusted for `host`?
pub fn is_trusted(config_dir: Option<&Path>, host: &str, fingerprint: &str) -> bool {
    let host = host.to_ascii_lowercase();
    let session = SESSION_TRUST
        .lock()
        .map(|list| list.iter().any(|(h, f)| *h == host && same_fingerprint(f, fingerprint)))
        .unwrap_or(false);
    session || trusted_on_disk(config_dir, &host, fingerprint)
}

fn trusted_on_disk(config_dir: Option<&Path>, host: &str, fingerprint: &str) -> bool {
    config_dir
        .map(store::trusted_certs)
        .unwrap_or_default()
        .iter()
        .any(|c: &TrustedCert| c.host == host && same_fingerprint(&c.fingerprint, fingerprint))
}

fn has_any_trust(config_dir: Option<&Path>, host: &str) -> bool {
    let host = host.to_ascii_lowercase();
    let session = SESSION_TRUST
        .lock()
        .map(|list| list.iter().any(|(h, _)| *h == host))
        .unwrap_or(false);
    session
        || config_dir
            .map(store::trusted_certs)
            .unwrap_or_default()
            .iter()
            .any(|c| c.host == host)
}

/// `host[:port]` of an http(s) URL, lower-cased, without credentials.
pub fn url_host(url: &str) -> Option<String> {
    let rest = url.split_once("://")?.1;
    let authority = rest.split(['/', '?', '#']).next()?;
    let authority = authority.rsplit('@').next()?;
    (!authority.is_empty()).then(|| authority.to_ascii_lowercase())
}

fn is_https(url: &str) -> bool {
    url.len() >= 8 && url[..8].eq_ignore_ascii_case("https://")
}

async fn current_fingerprint(url: &str, host: &str) -> Option<String> {
    if let Ok(cache) = FINGERPRINTS.lock() {
        if let Some((_, fp, at)) = cache.iter().find(|(h, _, _)| h == host) {
            if at.elapsed() < FINGERPRINT_CACHE_TTL {
                return Some(fp.clone());
            }
        }
    }
    let cert = probe_cert(url).await?;
    if cert.fingerprint.is_empty() {
        return None;
    }
    if let Ok(mut cache) = FINGERPRINTS.lock() {
        cache.retain(|(h, _, _)| h != host);
        cache.push((host.to_string(), cert.fingerprint.clone(), Instant::now()));
    }
    Some(cert.fingerprint)
}

/// Build the session for a command that talks to `url`: credentials, plus the
/// trust flag when the user trusted exactly the certificate the server presents.
pub async fn prepare(
    config_dir: Option<&Path>,
    url: Option<&str>,
    credentials: Option<&Credentials>,
) -> NetSession {
    let mut session = NetSession::from_credentials(credentials);
    if let (Some(dir), Some(url)) = (config_dir, url) {
        crate::access::decorate_session(&mut session, dir, url);
    }
    if let Some(url) = url.filter(|u| is_https(u)) {
        if let Some(host) = url_host(url) {
            if has_any_trust(config_dir, &host) {
                let trusted = match current_fingerprint(url, &host).await {
                    Some(fingerprint) => is_trusted(config_dir, &host, &fingerprint),
                    None => false,
                };
                if trusted {
                    session
                        .args
                        .push(format!("--trust-server-cert-failures={TRUST_FAILURES}"));
                }
            }
        }
    }
    session
}

// ---- error details ---------------------------------------------------------

/// `Authentication realm: <https://host:443> Name` from svn's stderr.
pub fn parse_realm(text: &str) -> Option<String> {
    text.lines().find_map(|line| {
        let rest = line.trim().strip_prefix("Authentication realm:")?;
        let rest = rest.trim();
        (!rest.is_empty()).then(|| rest.to_string())
    })
}

/// Failure names (`unknown-ca`, ...) that svn's description of an untrusted
/// certificate implies. Works on both the E230001 line and the interactive prompt.
pub fn parse_cert_failures(text: &str) -> Vec<String> {
    let flat = text.replace('\n', " ").to_ascii_lowercase();
    let flat = flat.split_whitespace().collect::<Vec<_>>().join(" ");
    let mut failures = Vec::new();
    let mut add = |name: &str, hit: bool| {
        if hit && !failures.iter().any(|f| f == name) {
            failures.push(name.to_string());
        }
    };
    add(
        "unknown-ca",
        flat.contains("not issued by a trusted authority") || flat.contains("issuer is not trusted"),
    );
    add(
        "cn-mismatch",
        flat.contains("hostname does not match") || flat.contains("different hostname"),
    );
    add("expired", flat.contains("has expired") || flat.contains("certificate expired"));
    add("not-yet-valid", flat.contains("not yet valid"));
    add("other", flat.contains("unknown error"));
    failures
}

/// Parse the certificate block svn prints before asking whether to trust it:
/// `Certificate information:` / `- Hostname:` / `- Valid: from X until Y` /
/// `- Issuer:` / `- Fingerprint:`. Anything missing stays empty.
pub fn parse_cert_prompt(text: &str) -> CertInfo {
    let mut cert = CertInfo::default();
    let (before, after) = match text.split_once("Certificate information:") {
        Some((b, a)) => (b, a),
        None => ("", text),
    };
    cert.failures = parse_cert_failures(before);
    for line in after.lines() {
        let line = line.trim().trim_start_matches('-').trim();
        if let Some(v) = line.strip_prefix("Hostname:") {
            cert.host = v.trim().to_string();
            cert.subject = cert.host.clone();
        } else if let Some(v) = line.strip_prefix("Valid:") {
            let v = v.trim();
            let v = v.strip_prefix("from").unwrap_or(v).trim();
            match v.split_once(" until ") {
                Some((from, until)) => {
                    cert.valid_from = from.trim().to_string();
                    cert.valid_until = until.trim().to_string();
                }
                None => cert.valid_from = v.to_string(),
            }
        } else if let Some(v) = line.strip_prefix("Issuer:") {
            cert.issuer = v.trim().to_string();
        } else if let Some(v) = line.strip_prefix("Fingerprint:") {
            cert.fingerprint = v.trim().to_string();
        }
    }
    cert.fingerprint_algo = fingerprint_algo(&cert.fingerprint).to_string();
    cert
}

/// The hash a colon-separated fingerprint was made with, judged by its byte count
/// (svn prints SHA-1, 20 bytes; newer builds may print SHA-256, 32 bytes).
fn fingerprint_algo(fingerprint: &str) -> &'static str {
    match fingerprint.split(':').filter(|b| !b.trim().is_empty()).count() {
        20 => "SHA-1",
        32 => "SHA-256",
        _ => "",
    }
}

/// Ask svn for the certificate of `url` (the interactive prompt prints it).
pub async fn probe_cert(url: &str) -> Option<CertInfo> {
    let text = probe_interactive_stderr(&["info", "--", url]).await.ok()?;
    text.contains("Certificate information:").then(|| parse_cert_prompt(&text))
}

/// Turn an svn failure into the frontend error, adding the auth realm or the
/// server certificate when that is what went wrong. `url` is the repository the
/// command talked to (used for the realm fallback and the certificate lookup).
pub async fn to_command_error(error: SvnError, url: Option<&str>) -> CommandError {
    to_command_error_in(error, url, None).await
}

/// [`to_command_error`] that also knows the session the command ran with: a refusal of the
/// client certificate it handed to svn is told from a server that asks for one.
pub async fn to_command_error_in(error: SvnError, url: Option<&str>, session: Option<&NetSession>) -> CommandError {
    let mut result = CommandError::from(error);
    crate::access::refine_error(&mut result, url, session).await;
    match result.kind {
        ErrorKind::AuthRequired => {
            result.realm = parse_realm(&result.message).or_else(|| url.and_then(url_host)).map(Box::new);
        }
        ErrorKind::CertUntrusted => {
            let mut cert = CertInfo { failures: parse_cert_failures(&result.message), ..CertInfo::default() };
            if let Some(url) = url {
                if let Some(probed) = probe_cert(url).await {
                    cert = probed;
                    if cert.failures.is_empty() {
                        cert.failures = parse_cert_failures(&result.message);
                    }
                }
                // The key the frontend sends back to `svn_trust_cert`.
                cert.host = url_host(url).unwrap_or(cert.host);
            }
            result.cert = Some(Box::new(cert));
        }
        _ => {}
    }
    result
}

/// One networked command: its session plus the URL used to enrich errors.
pub struct NetCall {
    pub session: NetSession,
    pub url: Option<String>,
}

impl NetCall {
    pub async fn for_url(
        config_dir: Option<&Path>,
        url: &str,
        credentials: Option<&Credentials>,
    ) -> Self {
        NetCall {
            session: prepare(config_dir, Some(url), credentials).await,
            url: Some(url.to_string()),
        }
    }

    /// For a working copy: the URL comes from `svn info` (a local operation).
    pub async fn for_wc(
        config_dir: Option<&Path>,
        path: &str,
        credentials: Option<&Credentials>,
    ) -> Self {
        let url = super::operations::info(path).await.ok().map(|i| i.url);
        NetCall {
            session: prepare(config_dir, url.as_deref(), credentials).await,
            url,
        }
    }

    pub async fn finish<T>(&self, result: Result<T, SvnError>) -> Result<T, CommandError> {
        match result {
            Ok(value) => Ok(value),
            Err(error) => Err(to_command_error_in(error, self.url.as_deref(), Some(&self.session)).await),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const PROMPT: &str = "Error validating server certificate for 'https://svn.example.com:443':
 - The certificate is not issued by a trusted authority. Use the
   fingerprint to validate the certificate manually!
 - The certificate hostname does not match.
 - The certificate has expired.
Certificate information:
 - Hostname: svn.internal
 - Valid: from Dec 15 14:37:16 2025 GMT until Jan 14 14:37:16 2026 GMT
 - Issuer: Dept, Acme, Springfield, XX
 - Fingerprint: 83:26:48:66:D8:20:F5:D5:A2:D2:70:3B:7A:97:5E:2E:1E:7A:15:87
(R)eject, accept (t)emporarily or accept (p)ermanently? svn: E170013: Unable";

    #[test]
    fn parses_certificate_prompt() {
        let cert = parse_cert_prompt(PROMPT);
        assert_eq!(cert.host, "svn.internal");
        assert_eq!(cert.valid_from, "Dec 15 14:37:16 2025 GMT");
        assert_eq!(cert.valid_until, "Jan 14 14:37:16 2026 GMT");
        assert_eq!(cert.issuer, "Dept, Acme, Springfield, XX");
        assert_eq!(
            cert.fingerprint,
            "83:26:48:66:D8:20:F5:D5:A2:D2:70:3B:7A:97:5E:2E:1E:7A:15:87"
        );
        assert_eq!(cert.failures, ["unknown-ca", "cn-mismatch", "expired"]);
        assert_eq!(cert.subject, "svn.internal");
        assert_eq!(cert.fingerprint_algo, "SHA-1");
    }

    #[test]
    fn missing_fields_stay_empty() {
        let cert = parse_cert_prompt("Certificate information:\n - Fingerprint: AA:BB\n");
        assert_eq!(cert.fingerprint, "AA:BB");
        assert!(cert.subject.is_empty() && cert.fingerprint_algo.is_empty());
        assert!(cert.host.is_empty() && cert.issuer.is_empty() && cert.valid_from.is_empty());
        assert!(cert.failures.is_empty());
        assert_eq!(parse_cert_prompt("nothing useful"), CertInfo::default());
    }

    #[test]
    fn failures_from_the_error_line() {
        assert_eq!(
            parse_cert_failures(
                "svn: E230001: Server SSL certificate verification failed: certificate issued for a different hostname, issuer is not trusted"
            ),
            ["unknown-ca", "cn-mismatch"]
        );
        assert_eq!(
            parse_cert_failures("certificate is not yet valid"),
            ["not-yet-valid"]
        );
    }

    #[test]
    fn realm_and_host() {
        let text = "svn: E170001: Authorization failed\nAuthentication realm: <https://svn.example.com:443> Company Repository\n";
        assert_eq!(
            parse_realm(text).as_deref(),
            Some("<https://svn.example.com:443> Company Repository")
        );
        assert_eq!(parse_realm("svn: E215004: nope"), None);
        assert_eq!(url_host("https://User@SVN.Example.com:8443/r/x").as_deref(), Some("svn.example.com:8443"));
        assert_eq!(url_host("file:///repo"), None);
    }

    #[tokio::test]
    async fn auth_error_gets_realm_with_host_fallback() {
        let text = "svn: E170013: Unable to connect\nsvn: E215004: No more credentials or we tried too many times.\n";
        let error = to_command_error(SvnError::CommandFailed(text.into()), Some("https://svn.example.com/repo")).await;
        assert_eq!(error.kind, ErrorKind::AuthRequired);
        assert_eq!(error.realm.as_deref().map(String::as_str), Some("svn.example.com"));
        let with_realm = format!("{text}Authentication realm: <https://svn.example.com:443> Repo\n");
        let error = to_command_error(SvnError::CommandFailed(with_realm), None).await;
        assert_eq!(error.realm.as_deref().map(String::as_str), Some("<https://svn.example.com:443> Repo"));
    }

    #[tokio::test]
    async fn cert_error_without_a_url_still_carries_failures() {
        let text = "svn: E170013: Unable\nsvn: E230001: Server SSL certificate verification failed: issuer is not trusted\n";
        let error = to_command_error(SvnError::CommandFailed(text.into()), None).await;
        assert_eq!(error.kind, ErrorKind::CertUntrusted);
        let cert = error.cert.unwrap();
        assert_eq!(cert.failures, ["unknown-ca"]);
        assert!(cert.fingerprint.is_empty());
    }

    #[test]
    fn credentials_become_arguments_and_stdin() {
        let none = NetSession::from_credentials(None);
        assert!(none.args.is_empty() && none.stdin.is_none());
        let remembered = NetSession::from_credentials(Some(&Credentials {
            username: "alice".into(),
            password: "pw".into(),
            remember: true,
        }));
        assert_eq!(remembered.args, ["--username", "alice", "--password-from-stdin"]);
        assert_eq!(remembered.stdin.as_deref(), Some("pw"));
        let forgotten = NetSession::from_credentials(Some(&Credentials {
            username: "bob".into(),
            password: "".into(),
            remember: false,
        }));
        assert_eq!(forgotten.args, ["--username", "bob", "--no-auth-cache"]);
        assert!(forgotten.stdin.is_none());
        let built = remembered.build(&["log", "--xml"], &["x"]);
        assert_eq!(built, ["log", "--xml", "--username", "alice", "--password-from-stdin", "--", "x"]);
    }

    #[test]
    fn trust_requires_the_same_fingerprint() {
        let dir = tempfile::tempdir().unwrap();
        trust_cert(Some(dir.path()), "Svn.Test:443", "AA:BB:CC", true).unwrap();
        assert!(is_trusted(Some(dir.path()), "svn.test:443", "aa:bb:cc"));
        assert!(!is_trusted(Some(dir.path()), "svn.test:443", "AA:BB:DD"));
        // A different config dir has nothing on disk, but the session remembers it.
        let other = tempfile::tempdir().unwrap();
        assert!(is_trusted(Some(other.path()), "svn.test:443", "AA:BB:CC"));
        assert!(!is_trusted(Some(other.path()), "svn.test:443", "AA:BB:DD"));
        // Session-only trust writes nothing.
        let session_only = tempfile::tempdir().unwrap();
        trust_cert(Some(session_only.path()), "only.session", "11:22", false).unwrap();
        assert!(store::trusted_certs(session_only.path()).is_empty());
        assert!(trust_cert(None, "h", "", false).is_err());
        assert!(trust_cert(None, "h", "FF", true).is_err());
    }

    #[tokio::test]
    async fn trust_flag_is_only_added_for_trusted_https_hosts() {
        let dir = tempfile::tempdir().unwrap();
        let none = prepare(Some(dir.path()), Some("https://unknown.host/repo"), None).await;
        assert!(none.args.is_empty());
        let file = prepare(Some(dir.path()), Some("file:///repo"), None).await;
        assert!(file.args.is_empty());
    }
}
