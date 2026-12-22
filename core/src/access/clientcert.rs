// Client certificates (https mutual TLS): the list of certificates per server, reading a
// PKCS#12 file locally, the temporary svn configuration directory that hands one to svn, and the
// TLS probe that tells "this server wants a certificate" from other connection failures.
// OpenSvn original code.
//
// The passphrase is kept in the system keychain only (or in memory for the run when the user chose
// not to remember it). svn gets it through a 0700 temporary configuration directory whose `servers`
// file (0600) names the certificate and passphrase; the directory is deleted when the command ends.
// Nothing is put on a command line and no decrypted private key is written.

use std::collections::HashMap;
use std::io::{Read, Write};
use std::net::{TcpStream, ToSocketAddrs};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use p12_keystore::{error::Error as P12Error, Pkcs12Archive};
use rustls::client::danger::{HandshakeSignatureValid, ServerCertVerified, ServerCertVerifier};
use rustls::pki_types::{CertificateDer, ServerName, UnixTime};
use rustls::sign::CertifiedKey;
use rustls::{DigitallySignedStruct, SignatureScheme};
use serde::{Deserialize, Serialize};
use sha1::{Digest, Sha1};

use crate::server::ssh::secret_store;
use crate::svn::error::{CommandError, ErrorKind};
use crate::svn::store::{format_utc, utc_now};

pub const STORE_FILE: &str = "client_certs.json";
/// A certificate that ends within this many days is reminded about.
pub const REMIND_DAYS: i64 = 14;

fn invalid(message: impl Into<String>) -> CommandError {
    CommandError::with_kind(ErrorKind::InvalidValue, message)
}

fn secret_account(server: &str) -> String {
    format!("client-cert:{server}")
}

// ---- servers -------------------------------------------------------------------------

/// `https://host:port` (lower case, default port 443) of an address or `host[:port]`.
pub fn normalize_server(input: &str) -> Result<String, CommandError> {
    let text = input.trim();
    let rest = match text.split_once("://") {
        Some((scheme, rest)) if scheme.eq_ignore_ascii_case("https") => rest,
        Some(_) => return Err(invalid(tr!("客户端证书只用于 https 地址"))),
        None => text,
    };
    let authority = rest.split(['/', '?', '#']).next().unwrap_or("");
    let authority = authority.rsplit('@').next().unwrap_or("").to_ascii_lowercase();
    let (host, port) = split_host_port(&authority);
    if host.is_empty() {
        return Err(invalid(tr!("服务器地址不能为空")));
    }
    Ok(format!("https://{host}:{}", port.unwrap_or(443)))
}

fn split_host_port(authority: &str) -> (String, Option<u16>) {
    if let Some(rest) = authority.strip_prefix('[') {
        // [v6]:port
        if let Some((host, after)) = rest.split_once(']') {
            return (format!("[{host}]"), after.strip_prefix(':').and_then(|p| p.parse().ok()));
        }
    }
    match authority.rsplit_once(':') {
        Some((host, port)) if port.chars().all(|c| c.is_ascii_digit()) && !port.is_empty() => (host.to_string(), port.parse().ok()),
        _ => (authority.to_string(), None),
    }
}

/// The host and port of a normalized server.
pub fn host_port(server: &str) -> Option<(String, u16)> {
    let rest = server.strip_prefix("https://")?;
    let (host, port) = split_host_port(rest);
    Some((host, port.unwrap_or(443)))
}

// ---- reading a PKCS#12 file ------------------------------------------------------------

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct CertDetails {
    /// The common name of the subject (or the whole subject when there is none).
    pub subject: String,
    pub subject_full: String,
    pub issuer: String,
    /// `YYYY-MM-DDTHH:MM:SSZ`.
    pub not_before: String,
    pub not_after: String,
    /// Whole days until `not_after` (negative once it ended).
    pub days_left: i64,
    pub expired: bool,
    /// SHA-1 of the certificate, `AA:BB:...`.
    pub fingerprint_sha1: String,
    pub has_private_key: bool,
}

pub fn now_secs() -> i64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs() as i64).unwrap_or(0)
}

fn colon_hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02X}")).collect::<Vec<_>>().join(":")
}

fn details_of(der: &[u8]) -> Result<CertDetails, CommandError> {
    let (_, cert) = x509_parser::parse_x509_certificate(der).map_err(|e| invalid(tr!("读不出证书：{e}", e)))?;
    let subject_full = cert.subject().to_string();
    let subject = cert
        .subject()
        .iter_common_name()
        .next()
        .and_then(|cn| cn.as_str().ok())
        .map(str::to_string)
        .unwrap_or_else(|| subject_full.clone());
    let not_before = cert.validity().not_before.timestamp();
    let not_after = cert.validity().not_after.timestamp();
    let now = now_secs();
    Ok(CertDetails {
        subject,
        subject_full,
        issuer: cert.issuer().to_string(),
        not_before: format_utc(not_before),
        not_after: format_utc(not_after),
        days_left: (not_after - now).div_euclid(86_400),
        expired: not_after < now,
        fingerprint_sha1: colon_hex(Sha1::digest(der).as_slice()),
        has_private_key: true,
    })
}

fn looks_like_certificate(data: &[u8]) -> bool {
    data.windows(27).any(|w| w == b"-----BEGIN CERTIFICATE-----") || x509_parser::parse_x509_certificate(data).is_ok()
}

/// Open the PKCS#12 `file` with `passphrase` and describe its certificate. Errors: `cert_bad_passphrase`,
/// `cert_no_key` (only a certificate, or no private key inside), `invalid_value` (not a certificate file).
pub fn inspect(file: &str, passphrase: &str) -> Result<CertDetails, CommandError> {
    let data = std::fs::read(file).map_err(|e| invalid(tr!("读不了证书文件：{e}", e)))?;
    inspect_bytes(&data, passphrase)
}

pub fn inspect_bytes(data: &[u8], passphrase: &str) -> Result<CertDetails, CommandError> {
    let archive = match Pkcs12Archive::from_pkcs12(data, passphrase) {
        Ok(archive) => archive,
        Err(error) => return Err(open_failure(data, &error)),
    };
    if archive.keys.is_empty() {
        return Err(CommandError::with_kind(ErrorKind::CertNoKey, tr!("这个文件里只有证书、没有私钥。要用带私钥的 .p12 或 .pfx")));
    }
    // The certificate that belongs to the key (same local key id), else the first one.
    let leaf = archive
        .keys
        .iter()
        .find_map(|key| {
            let id = key.local_key_id.as_ref()?;
            archive.certs.iter().find(|c| c.local_key_id.as_deref() == Some(id.as_ref()))
        })
        .or_else(|| archive.certs.first())
        .ok_or_else(|| CommandError::with_kind(ErrorKind::CertNoKey, tr!("这个文件里有私钥但没有证书")))?;
    details_of(leaf.cert.as_der())
}

fn open_failure(data: &[u8], error: &P12Error) -> CommandError {
    match error {
        // A wrong passphrase shows as a failed MAC or as garbage when decrypting.
        P12Error::MacError(_) | P12Error::UnpadError | P12Error::Pkcs5Error(_) | P12Error::InvalidPrivateKey | P12Error::InvalidLength => {
            CommandError::with_kind(ErrorKind::CertBadPassphrase, tr!("口令不对，打不开这个证书"))
        }
        _ if looks_like_certificate(data) => {
            CommandError::with_kind(ErrorKind::CertNoKey, tr!("这个文件里只有证书、没有私钥。要用带私钥的 .p12 或 .pfx，.cer 和 .crt 不行"))
        }
        other => invalid(tr!("不是 .p12 或 .pfx 证书文件：{other}", other)),
    }
}

// ---- the saved certificates --------------------------------------------------------------

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct StoredCert {
    pub server: String,
    pub file: String,
    pub subject: String,
    pub issuer: String,
    pub not_before: String,
    pub not_after: String,
    pub fingerprint_sha1: String,
    /// The passphrase is in the system keychain (`true`) or asked for each run (`false`).
    pub remember: bool,
    /// The day (`YYYY-MM-DD`) the expiry reminder was last given.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_reminded: Option<String>,
    #[serde(default)]
    pub added_at: i64,
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct ClientCertEntry {
    #[serde(flatten)]
    pub cert: StoredCert,
    pub days_left: i64,
    pub expired: bool,
    /// Ends within `REMIND_DAYS` days (or already ended).
    pub expires_soon: bool,
    pub file_exists: bool,
    /// `keychain`, `memory` (typed this run) or `ask`.
    pub passphrase: &'static str,
}

static MEMORY: Mutex<Option<HashMap<String, String>>> = Mutex::new(None);

fn memory_get(server: &str) -> Option<String> {
    MEMORY.lock().ok()?.as_ref()?.get(server).cloned()
}

fn memory_set(server: &str, secret: Option<&str>) {
    if let Ok(mut guard) = MEMORY.lock() {
        let map = guard.get_or_insert_with(HashMap::new);
        match secret {
            Some(s) => map.insert(server.to_string(), s.to_string()),
            None => map.remove(server),
        };
    }
}

fn load(dir: &Path) -> Vec<StoredCert> {
    std::fs::read_to_string(dir.join(STORE_FILE)).ok().and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default()
}

fn save(dir: &Path, list: &[StoredCert]) -> Result<(), CommandError> {
    std::fs::create_dir_all(dir).map_err(|e| CommandError::other(tr!("无法创建配置目录：{e}", e)))?;
    let text = serde_json::to_string_pretty(list).map_err(|e| CommandError::other(e.to_string()))?;
    let tmp = dir.join(format!("{STORE_FILE}.tmp"));
    std::fs::write(&tmp, text).map_err(|e| CommandError::other(tr!("无法写入 {STORE_FILE}：{e}", STORE_FILE, e)))?;
    std::fs::rename(&tmp, dir.join(STORE_FILE)).map_err(|e| CommandError::other(tr!("无法写入 {STORE_FILE}：{e}", STORE_FILE, e)))
}

fn entry_of(cert: StoredCert) -> ClientCertEntry {
    let end = parse_utc(&cert.not_after).unwrap_or(0);
    let now = now_secs();
    let days_left = (end - now).div_euclid(86_400);
    let passphrase = if cert.remember {
        "keychain"
    } else if memory_get(&cert.server).is_some() {
        "memory"
    } else {
        "ask"
    };
    ClientCertEntry {
        days_left,
        expired: end < now,
        expires_soon: days_left <= REMIND_DAYS,
        file_exists: Path::new(&cert.file).is_file(),
        passphrase,
        cert,
    }
}

/// `YYYY-MM-DDTHH:MM:SSZ` to unix seconds.
pub fn parse_utc(text: &str) -> Option<i64> {
    let (date, time) = text.trim_end_matches('Z').split_once('T')?;
    let mut d = date.split('-').map(|p| p.parse::<i64>().ok());
    let (y, m, day) = (d.next()??, d.next()??, d.next()??);
    let mut t = time.split(':').map(|p| p.parse::<i64>().ok());
    let (h, mi, s) = (t.next()??, t.next()??, t.next()??);
    let y2 = if m <= 2 { y - 1 } else { y };
    let era = y2.div_euclid(400);
    let yoe = y2 - era * 400;
    let doy = (153 * (if m > 2 { m - 3 } else { m + 9 }) + 2) / 5 + day - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    let days = era * 146_097 + doe - 719_468;
    Some(days * 86_400 + h * 3600 + mi * 60 + s)
}

pub fn list(dir: &Path) -> Vec<ClientCertEntry> {
    load(dir).into_iter().map(entry_of).collect()
}

/// Save the certificate for `server` after opening it locally. A second call for the same server
/// replaces the first.
pub fn set(dir: &Path, server: &str, file: &str, passphrase: &str, remember: bool) -> Result<ClientCertEntry, CommandError> {
    let server = normalize_server(server)?;
    if passphrase.contains(['\n', '\r']) {
        return Err(invalid(tr!("口令里不能有换行")));
    }
    let details = inspect(file, passphrase)?;
    let account = secret_account(&server);
    if remember {
        secret_store().set(&account, passphrase)?;
        memory_set(&server, None);
    } else {
        secret_store().delete(&account);
        memory_set(&server, Some(passphrase));
    }
    let mut list = load(dir);
    let last_reminded = list.iter().find(|c| c.server == server && c.fingerprint_sha1 == details.fingerprint_sha1).and_then(|c| c.last_reminded.clone());
    list.retain(|c| c.server != server);
    let stored = StoredCert {
        server,
        file: file.to_string(),
        subject: details.subject,
        issuer: details.issuer,
        not_before: details.not_before,
        not_after: details.not_after,
        fingerprint_sha1: details.fingerprint_sha1,
        remember,
        last_reminded,
        added_at: now_secs(),
    };
    list.push(stored.clone());
    save(dir, &list)?;
    Ok(entry_of(stored))
}

/// Forget the certificate of `server`: the entry and the passphrase. The file is left alone.
pub fn remove(dir: &Path, server: &str) -> Result<(), CommandError> {
    let server = normalize_server(server)?;
    let mut list = load(dir);
    let before = list.len();
    list.retain(|c| c.server != server);
    secret_store().delete(&secret_account(&server));
    memory_set(&server, None);
    if list.len() != before {
        save(dir, &list)?;
    }
    Ok(())
}

/// Give the passphrase of a certificate that is not remembered, for this run.
pub fn unlock(dir: &Path, server: &str, passphrase: &str) -> Result<ClientCertEntry, CommandError> {
    let server = normalize_server(server)?;
    let stored = load(dir).into_iter().find(|c| c.server == server).ok_or_else(|| CommandError::with_kind(ErrorKind::NotFound, tr!("没有保存这个服务器的证书")))?;
    inspect(&stored.file, passphrase)?;
    memory_set(&server, Some(passphrase));
    Ok(entry_of(stored))
}

/// Certificates that end within `REMIND_DAYS` days and were not reminded about today. Each is
/// reminded once a day: asking marks them.
pub fn due_reminders(dir: &Path) -> Result<Vec<ClientCertEntry>, CommandError> {
    let today = utc_now()[..10].to_string();
    let mut list = load(dir);
    let mut due = Vec::new();
    for cert in list.iter_mut() {
        let entry = entry_of(cert.clone());
        if entry.expires_soon && cert.last_reminded.as_deref() != Some(today.as_str()) {
            cert.last_reminded = Some(today.clone());
            let mut shown = entry;
            shown.cert.last_reminded = Some(today.clone());
            due.push(shown);
        }
    }
    if !due.is_empty() {
        save(dir, &list)?;
    }
    Ok(due)
}

/// The passphrase of a saved certificate: keychain, or this run's memory.
fn passphrase_of(cert: &StoredCert) -> Option<String> {
    if cert.remember {
        secret_store().get(&secret_account(&cert.server))
    } else {
        memory_get(&cert.server)
    }
}

// ---- the temporary svn configuration --------------------------------------------------------

/// svn's own configuration directory (`~/.subversion`, `%APPDATA%\Subversion`).
pub fn default_svn_config_dir() -> Option<PathBuf> {
    #[cfg(windows)]
    {
        std::env::var_os("APPDATA").map(|a| PathBuf::from(a).join("Subversion"))
    }
    #[cfg(not(windows))]
    {
        std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".subversion"))
    }
}

#[cfg(unix)]
fn restrict(path: &Path, mode: u32) {
    use std::os::unix::fs::PermissionsExt;
    let _ = std::fs::set_permissions(path, std::fs::Permissions::from_mode(mode));
}

#[cfg(not(unix))]
fn restrict(_path: &Path, _mode: u32) {}

fn write_private(path: &Path, text: &str) -> std::io::Result<()> {
    let mut options = std::fs::OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    let mut file = options.open(path)?;
    file.write_all(text.as_bytes())?;
    restrict(path, 0o600);
    Ok(())
}

#[cfg(unix)]
fn link_dir(from: &Path, to: &Path) -> std::io::Result<()> {
    std::os::unix::fs::symlink(from, to)
}

#[cfg(not(unix))]
fn link_dir(from: &Path, to: &Path) -> std::io::Result<()> {
    // No symbolic link without a privilege: copy, so the saved logins are still found.
    copy_tree(from, to)
}

#[cfg(not(unix))]
fn copy_tree(from: &Path, to: &Path) -> std::io::Result<()> {
    std::fs::create_dir_all(to)?;
    for entry in std::fs::read_dir(from)? {
        let entry = entry?;
        let target = to.join(entry.file_name());
        if entry.file_type()?.is_dir() {
            copy_tree(&entry.path(), &target)?;
        } else {
            std::fs::copy(entry.path(), target)?;
        }
    }
    Ok(())
}

/// One certificate for one host, for the `servers` file.
pub struct CertUse<'a> {
    pub host: &'a str,
    pub file: &'a str,
    pub passphrase: &'a str,
}

/// A temporary svn configuration directory (mode 0700) holding the original `config`, the original
/// `servers` plus one group per certificate, and a link to the original `auth` directory (saved
/// logins and trusted server certificates stay available). It is deleted when the value drops.
pub fn build_temp_config(original: Option<&Path>, certs: &[CertUse<'_>]) -> std::io::Result<tempfile::TempDir> {
    let dir = tempfile::Builder::new().prefix("opensvn-svn-config-").tempdir()?;
    restrict(dir.path(), 0o700);
    let read = |name: &str| original.and_then(|o| std::fs::read_to_string(o.join(name)).ok());
    if let Some(config) = read("config") {
        write_private(&dir.path().join("config"), &config)?;
    }
    let mut servers = read("servers").unwrap_or_default();
    if !servers.is_empty() && !servers.ends_with('\n') {
        servers.push('\n');
    }
    // A repeated `[groups]` section adds to the first one when svn reads the file.
    servers.push_str("\n[groups]\n");
    for (i, cert) in certs.iter().enumerate() {
        servers.push_str(&format!("opensvn-cc-{i} = {}\n", cert.host));
    }
    for (i, cert) in certs.iter().enumerate() {
        servers.push_str(&format!("\n[opensvn-cc-{i}]\nssl-client-cert-file = {}\n", cert.file));
        if !cert.passphrase.is_empty() {
            servers.push_str(&format!("ssl-client-cert-password = {}\n", cert.passphrase));
        }
    }
    write_private(&dir.path().join("servers"), &servers)?;
    if let Some(auth) = original.map(|o| o.join("auth")).filter(|a| a.is_dir()) {
        link_dir(&auth, &dir.path().join("auth"))?;
    }
    Ok(dir)
}

/// What a command that talks to `url` needs when a certificate is saved for its server.
pub struct ClientCertSession {
    pub dir: tempfile::TempDir,
    pub server: String,
}

/// The temporary configuration for `url`, when a certificate is saved for its server and its file
/// and passphrase can be had. `original` is svn's own configuration directory.
pub fn session_for(config_dir: &Path, url: &str, original: Option<&Path>) -> Option<ClientCertSession> {
    if !url.get(..8).is_some_and(|s| s.eq_ignore_ascii_case("https://")) {
        return None;
    }
    let server = normalize_server(url).ok()?;
    let cert = load(config_dir).into_iter().find(|c| c.server == server)?;
    if !Path::new(&cert.file).is_file() {
        return None;
    }
    let passphrase = passphrase_of(&cert).unwrap_or_default();
    let (host, _) = host_port(&server)?;
    let dir = build_temp_config(original, &[CertUse { host: &host, file: &cert.file, passphrase: &passphrase }]).ok()?;
    Some(ClientCertSession { dir, server })
}

// ---- TLS probe ---------------------------------------------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Probe {
    /// The server asked for a client certificate during the handshake.
    Required,
    /// The handshake went through without a request for one.
    NotRequired,
    /// The server could not be reached or the handshake failed for another reason.
    Unknown,
}

#[derive(Debug)]
struct AcceptAnyServer;

impl ServerCertVerifier for AcceptAnyServer {
    fn verify_server_cert(&self, _: &CertificateDer<'_>, _: &[CertificateDer<'_>], _: &ServerName<'_>, _: &[u8], _: UnixTime) -> Result<ServerCertVerified, rustls::Error> {
        Ok(ServerCertVerified::assertion())
    }
    fn verify_tls12_signature(&self, _: &[u8], _: &CertificateDer<'_>, _: &DigitallySignedStruct) -> Result<HandshakeSignatureValid, rustls::Error> {
        Ok(HandshakeSignatureValid::assertion())
    }
    fn verify_tls13_signature(&self, _: &[u8], _: &CertificateDer<'_>, _: &DigitallySignedStruct) -> Result<HandshakeSignatureValid, rustls::Error> {
        Ok(HandshakeSignatureValid::assertion())
    }
    #[allow(deprecated)]
    fn supported_verify_schemes(&self) -> Vec<SignatureScheme> {
        rustls::crypto::ring::default_provider().signature_verification_algorithms.supported_schemes()
    }
}

/// Notes that the server asked for a certificate, and has none to give.
#[derive(Debug, Default)]
struct AskedForCert(Arc<AtomicBool>);

impl rustls::client::ResolvesClientCert for AskedForCert {
    fn resolve(&self, _: &[&[u8]], _: &[SignatureScheme]) -> Option<Arc<CertifiedKey>> {
        self.0.store(true, Ordering::SeqCst);
        None
    }
    fn has_certs(&self) -> bool {
        false
    }
}

/// One TLS handshake with `host:port` that does not check the server certificate and has no client
/// certificate: does the server ask for one? Nothing is sent after the handshake.
#[allow(deprecated)]
pub fn probe(host: &str, port: u16, timeout: Duration) -> Probe {
    let asked = Arc::new(AtomicBool::new(false));
    let provider = Arc::new(rustls::crypto::ring::default_provider());
    let Ok(builder) = rustls::ClientConfig::builder_with_provider(provider).with_safe_default_protocol_versions() else {
        return Probe::Unknown;
    };
    let config = builder
        .dangerous()
        .with_custom_certificate_verifier(Arc::new(AcceptAnyServer))
        .with_client_cert_resolver(Arc::new(AskedForCert(asked.clone())));
    let Ok(name) = ServerName::try_from(host.trim_matches(['[', ']']).to_string()) else { return Probe::Unknown };
    let Ok(mut connection) = rustls::ClientConnection::new(Arc::new(config), name) else { return Probe::Unknown };
    let Some(address) = (host.trim_matches(['[', ']']), port).to_socket_addrs().ok().and_then(|mut a| a.next()) else {
        return Probe::Unknown;
    };
    let Ok(mut tcp) = TcpStream::connect_timeout(&address, timeout) else { return Probe::Unknown };
    let _ = tcp.set_read_timeout(Some(timeout));
    let _ = tcp.set_write_timeout(Some(timeout));
    let mut alert_means_certificate = false;
    while connection.is_handshaking() {
        match connection.complete_io(&mut tcp) {
            Ok(_) => {}
            Err(error) => {
                // A server that insists on a certificate ends the handshake with an alert.
                let text = error.to_string().to_ascii_lowercase();
                alert_means_certificate = text.contains("certificaterequired") || text.contains("certificate required") || text.contains("bad certificate") || text.contains("badcertificate");
                break;
            }
        }
    }
    // TLS 1.3 only reports the server's refusal on the next read.
    if !connection.is_handshaking() && !asked.load(Ordering::SeqCst) {
        let _ = connection.writer().flush();
        let mut byte = [0u8; 1];
        let _ = connection.reader().read(&mut byte);
    }
    if asked.load(Ordering::SeqCst) || alert_means_certificate {
        Probe::Required
    } else if connection.is_handshaking() {
        Probe::Unknown
    } else {
        Probe::NotRequired
    }
}

/// [`probe`] on a worker thread (the handshake blocks).
pub async fn probe_async(host: String, port: u16) -> Probe {
    tokio::task::spawn_blocking(move || probe(&host, port, Duration::from_secs(8))).await.unwrap_or(Probe::Unknown)
}

/// Why a server refused the certificate, from svn's error text.
pub fn rejection_reason(text: &str) -> &'static str {
    let lower = text.to_ascii_lowercase();
    if lower.contains("certificate expired") || lower.contains("expired") {
        "expired"
    } else if lower.contains("unknown ca") || lower.contains("unknown_ca") || lower.contains("unable to get local issuer") {
        "unknown_ca"
    } else if lower.contains("revoked") {
        "revoked"
    } else if lower.contains("bad certificate") || lower.contains("bad_certificate") {
        "bad_certificate"
    } else {
        "other"
    }
}

/// Does svn's error say that the TLS handshake failed (the server did not accept what it was given)?
pub fn is_handshake_refusal(text: &str) -> bool {
    let lower = text.to_ascii_lowercase();
    text.contains("E120171") || lower.contains("ssl handshake failed") || lower.contains("sslv3 alert") || lower.contains("tlsv1 alert") || lower.contains("certificate required")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn servers_are_normalized() {
        assert_eq!(normalize_server("https://User@SVN.Example.com/repo/x").unwrap(), "https://svn.example.com:443");
        assert_eq!(normalize_server("svn.example.com:8443").unwrap(), "https://svn.example.com:8443");
        assert_eq!(normalize_server("https://[::1]:9000/r").unwrap(), "https://[::1]:9000");
        assert_eq!(normalize_server("http://x/").unwrap_err().kind, ErrorKind::InvalidValue);
        assert_eq!(normalize_server("  ").unwrap_err().kind, ErrorKind::InvalidValue);
        assert_eq!(host_port("https://svn.example.com:8443"), Some(("svn.example.com".into(), 8443)));
    }

    #[test]
    fn utc_round_trips() {
        assert_eq!(parse_utc("2026-12-20T08:30:15Z"), Some(1_797_755_415));
        assert_eq!(parse_utc(&format_utc(1_700_000_000)), Some(1_700_000_000));
        assert_eq!(parse_utc("nonsense"), None);
    }

    #[test]
    fn handshake_refusals_and_reasons() {
        assert!(is_handshake_refusal("svn: E120171: Error running context: An unknown error occurred (sslv3 alert certificate expired)"));
        assert!(!is_handshake_refusal("svn: E170001: Authorization failed"));
        assert_eq!(rejection_reason("sslv3 alert certificate expired"), "expired");
        assert_eq!(rejection_reason("tlsv1 alert unknown ca"), "unknown_ca");
        assert_eq!(rejection_reason("sslv3 alert bad certificate"), "bad_certificate");
        assert_eq!(rejection_reason("who knows"), "other");
    }
}
