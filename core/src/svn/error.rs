// Structured errors for the frontend: parse `svn: E######: message` from stderr.

use serde::{Deserialize, Serialize};

use super::executor::SvnError;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ErrorKind {
    Locked,
    OutOfDate,
    AuthRequired,
    CertUntrusted,
    NotWorkingCopy,
    Conflict,
    EmptyOutput,
    Timeout,
    NotFound,
    DestNotEmpty,
    Binary,
    Cancelled,
    /// The local snapshot could not be written; the operation was not run.
    SnapshotFailed,
    /// Unresolved conflicts block the operation (undo update).
    HasConflicts,
    /// A changelist, branch or tag with this name already exists.
    DuplicateName,
    /// A branch or tag name that is empty or has forbidden characters.
    InvalidName,
    /// Local changes block a merge.
    NotClean,
    /// A mixed-revision working copy blocks a merge.
    MixedRevisions,
    /// The server's authorization (authz) refused the write.
    AuthzDenied,
    /// A server hook (pre-commit) refused the commit; see `hook_output`.
    HookRejected,
    /// Server management: svnadmin / svnserve / svnlook was not found on the node.
    ToolMissing,
    /// Server management: the port is taken by something that is not svnserve.
    PortInUse,
    /// Server management: an svnserve OpenSvn did not start is already listening.
    ExternalSvnserve,
    /// Server management: the operation needs svnserve stopped or the repository idle.
    ServerBusy,
    /// Server management: the confirmation name does not match.
    ConfirmMismatch,
    /// Server management: the authz text does not parse or validate.
    AuthzInvalid,
    /// Server management: saving would leave nobody able to write anything.
    AuthzLockedOut,
    /// Server management: the file changed on the server since it was read.
    AuthzChanged,
    /// Server management: the item is still referenced (a group used by rules).
    InUse,
    /// Remote node: the SSH server cannot be reached (refused, unreachable, 10 second timeout).
    SshUnreachable,
    /// Remote node: the host key is not trusted yet; `fingerprint` says what it is.
    SshHostUnknown,
    /// Remote node: the host key differs from the trusted one (`old_fingerprint` / `fingerprint`).
    SshHostChanged,
    /// Remote node: the key, passphrase or password was refused.
    SshAuthFailed,
    /// Remote node: no permission on a file or directory; `fix_command` says what to run by hand.
    RemotePermission,
    /// Remote node: svnserve is managed on the server itself, not by OpenSvn.
    RemoteManaged,
    Other,
}

/// A host key as OpenSSH shows it: `ED25519` and the base64 (no padding) SHA256.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct Fingerprint {
    pub algo: String,
    pub sha256: String,
}

/// What remote (SSH) errors carry on top of kind and message; flattened into the error object.
#[derive(Debug, Clone, Serialize, Default, PartialEq, Eq)]
pub struct RemoteExtra {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub fingerprint: Option<Fingerprint>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub old_fingerprint: Option<Fingerprint>,
    /// A command the user runs by hand (OpenSvn never runs sudo).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub fix_command: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub fix_note: Option<String>,
    /// The remote file or directory an error is about.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub path: Option<String>,
}

/// What every command returns on failure: `{ kind, code, message }`.
#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct CommandError {
    pub kind: ErrorKind,
    pub code: Option<String>,
    pub message: String,
    /// Only for `auth_required`: the authentication realm (or the URL host).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub realm: Option<String>,
    /// Only for `cert_untrusted`: what could be read of the server certificate.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cert: Option<Box<CertInfo>>,
    /// Only for `hook_rejected`: what the hook printed, without svn's own prefix lines.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub hook_output: Option<Box<String>>,
    /// Switch / merge that stopped half way: the snapshot to undo it with.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub snapshot_id: Option<Box<String>>,
    /// Remote nodes: fingerprints, the command to fix it by hand, the path.
    #[serde(flatten, skip_serializing_if = "Option::is_none")]
    pub remote: Option<Box<RemoteExtra>>,
}

/// Server certificate details for an untrusted-certificate error. Fields svn did
/// not report are empty; nothing is invented.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, Default)]
pub struct CertInfo {
    pub host: String,
    /// Who the certificate was issued to: the `Hostname:` svn prints (the certificate's CN).
    #[serde(default)]
    pub subject: String,
    pub fingerprint: String,
    /// `SHA-1` / `SHA-256`, from the length of the fingerprint; empty when there is none.
    #[serde(default)]
    pub fingerprint_algo: String,
    pub valid_from: String,
    pub valid_until: String,
    pub issuer: String,
    pub failures: Vec<String>,
}

impl CommandError {
    /// An error of a given kind with a ready-made message (server management).
    pub fn with_kind(kind: ErrorKind, message: impl Into<String>) -> Self {
        CommandError::plain(kind, None, message.into())
    }

    pub fn other(message: impl Into<String>) -> Self {
        CommandError {
            kind: ErrorKind::Other,
            code: None,
            message: message.into(),
            realm: None,
            cert: None,
            hook_output: None,
            snapshot_id: None,
            remote: None,
        }
    }

    /// Add remote details (fingerprints, fix command, path).
    pub fn with_remote(mut self, change: impl FnOnce(&mut RemoteExtra)) -> Self {
        let mut extra = self.remote.take().map(|b| *b).unwrap_or_default();
        change(&mut extra);
        self.remote = Some(Box::new(extra));
        self
    }

    fn plain(kind: ErrorKind, code: Option<String>, message: String) -> Self {
        CommandError { kind, code, message, realm: None, cert: None, hook_output: None, snapshot_id: None, remote: None }
    }

    /// The same error, carrying the snapshot an interrupted switch / merge left behind.
    pub fn with_snapshot(mut self, snapshot_id: Option<String>) -> Self {
        self.snapshot_id = snapshot_id.map(Box::new);
        self
    }
}

impl std::fmt::Display for CommandError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.message)
    }
}

impl From<String> for CommandError {
    fn from(message: String) -> Self {
        CommandError::other(message)
    }
}

impl From<&str> for CommandError {
    fn from(message: &str) -> Self {
        CommandError::other(message)
    }
}

pub fn kind_for_code(code: &str) -> ErrorKind {
    match code {
        "E155004" => ErrorKind::Locked,
        "E155011" | "E160028" | "E170004" => ErrorKind::OutOfDate,
        "E170001" | "E215004" => ErrorKind::AuthRequired,
        "E230001" => ErrorKind::CertUntrusted,
        "E155007" => ErrorKind::NotWorkingCopy,
        "E155015" => ErrorKind::Conflict,
        "E220004" => ErrorKind::AuthzDenied,
        "E165001" => ErrorKind::HookRejected,
        _ => ErrorKind::Other,
    }
}

/// All `E######` codes in the text, in order.
pub fn all_codes(text: &str) -> Vec<String> {
    text.lines().filter_map(code_in_line).collect()
}

/// svn reports a connection failure (E170013) first and the real cause (auth,
/// certificate) on a later line, so look at every code: certificate and
/// authentication causes win over the first code.
fn classify(text: &str, first: Option<String>) -> (ErrorKind, Option<String>) {
    let codes = all_codes(text);
    // svnserve answers a write by an account without any write access with E170001
    // "Authorization failed" inside a failed commit: that is a refusal, not a login prompt.
    if text.contains("Commit failed") && text.contains("Authorization failed") && codes.iter().any(|c| c == "E170001") {
        return (ErrorKind::AuthzDenied, Some("E170001".to_string()));
    }
    for wanted in [ErrorKind::CertUntrusted, ErrorKind::AuthRequired] {
        if let Some(code) = codes.iter().find(|c| kind_for_code(c) == wanted) {
            return (wanted, Some(code.clone()));
        }
    }
    // A refused write: the code can sit on a later line than the first one.
    if let Some(code) = codes.iter().find(|c| kind_for_code(c) == ErrorKind::HookRejected) {
        return (ErrorKind::HookRejected, Some(code.clone()));
    }
    if let Some(code) = codes.iter().find(|c| kind_for_code(c) == ErrorKind::AuthzDenied) {
        return (ErrorKind::AuthzDenied, Some(code.clone()));
    }
    // Over http an authz refusal is E175013 / E195023 with a 403 in the message.
    if let Some(code) = codes.iter().find(|c| matches!(c.as_str(), "E175013" | "E195023")) {
        if text.contains("403") {
            return (ErrorKind::AuthzDenied, Some(code.clone()));
        }
    }
    let kind = first.as_deref().map(kind_for_code).unwrap_or(ErrorKind::Other);
    (kind, first)
}

/// What a pre-commit hook printed: the lines after svn's
/// `Commit blocked by pre-commit hook (exit code N) with output:` line, as they are.
pub fn hook_output_of(text: &str) -> String {
    let lines: Vec<&str> = text.lines().collect();
    let Some(at) = lines.iter().position(|l| l.contains("blocked by pre-commit hook") && l.trim_end().ends_with("output:"))
    else {
        return String::new();
    };
    lines[at + 1..].join("\n").trim_end().to_string()
}

/// Find the first `svn: E######: ...` line. Returns (code, text from that line on).
pub fn parse_stderr(text: &str) -> (Option<String>, String) {
    let trimmed = text.trim();
    let mut offset = 0;
    for line in trimmed.split_inclusive('\n') {
        if let Some(code) = code_in_line(line) {
            return (Some(code), trimmed[offset..].trim().to_string());
        }
        offset += line.len();
    }
    (None, trimmed.to_string())
}

fn code_in_line(line: &str) -> Option<String> {
    let rest = line.trim_start().strip_prefix("svn: ")?;
    let rest = rest.strip_prefix('E')?;
    let digits: String = rest.chars().take_while(|c| c.is_ascii_digit()).collect();
    (digits.len() == 6).then(|| format!("E{digits}"))
}

impl From<SvnError> for CommandError {
    fn from(error: SvnError) -> Self {
        match error {
            SvnError::CommandFailed(text) => {
                let (code, message) = parse_stderr(&text);
                let (kind, code) = classify(&text, code);
                let mut error = CommandError::plain(kind, code, message);
                if kind == ErrorKind::HookRejected {
                    error.hook_output = Some(Box::new(hook_output_of(&text)));
                }
                error
            }
            SvnError::SvnNotFound => {
                CommandError::plain(ErrorKind::NotFound, None, error.to_string())
            }
            SvnError::Timeout => CommandError::plain(ErrorKind::Timeout, None, error.to_string()),
            SvnError::EmptyOutput(message) => {
                CommandError::plain(ErrorKind::EmptyOutput, None, message)
            }
            SvnError::Cancelled => {
                CommandError::plain(ErrorKind::Cancelled, None, error.to_string())
            }
            SvnError::SnapshotFailed(message) => {
                CommandError::plain(ErrorKind::SnapshotFailed, None, message)
            }
            SvnError::HasConflicts(message) => {
                CommandError::plain(ErrorKind::HasConflicts, None, message)
            }
            SvnError::DuplicateName(message) => {
                CommandError::plain(ErrorKind::DuplicateName, None, message)
            }
            SvnError::InvalidName(message) => CommandError::plain(ErrorKind::InvalidName, None, message),
            SvnError::NotClean(message) => CommandError::plain(ErrorKind::NotClean, None, message),
            SvnError::MixedRevisions(message) => {
                CommandError::plain(ErrorKind::MixedRevisions, None, message)
            }
            SvnError::PathNotFound(message) => {
                let (code, text) = parse_stderr(&message);
                CommandError::plain(ErrorKind::NotFound, code, text)
            }
            SvnError::Binary(message) => CommandError::plain(ErrorKind::Binary, None, message),
            SvnError::DestNotEmpty(message) => {
                CommandError::plain(ErrorKind::DestNotEmpty, None, message)
            }
            other => CommandError::other(other.to_string()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_code_and_message() {
        let text = "\nsvn: E155004: Working copy '/x' locked.\nsvn: E155004: run 'svn cleanup'\n";
        let error = CommandError::from(SvnError::CommandFailed(text.into()));
        assert_eq!(error.kind, ErrorKind::Locked);
        assert_eq!(error.code.as_deref(), Some("E155004"));
        assert!(error.message.starts_with("svn: E155004: Working copy"));
    }

    #[test]
    fn svnserve_read_only_commit_is_authz_denied() {
        let text = "svn: E170001: Commit failed (details follow):\nsvn: E170001: Authorization failed\n";
        let error = CommandError::from(SvnError::CommandFailed(text.into()));
        assert_eq!(error.kind, ErrorKind::AuthzDenied);
        assert_eq!(error.code.as_deref(), Some("E170001"));
        // The same code without a commit (a bad password) still asks for a login.
        let login = "svn: E170001: Authentication error from server: Password incorrect\n";
        assert_eq!(CommandError::from(SvnError::CommandFailed(login.into())).kind, ErrorKind::AuthRequired);
        let read = "svn: E170013: Unable to connect to a repository at URL 'svn://x/r'\nsvn: E170001: Authorization failed\n";
        assert_eq!(CommandError::from(SvnError::CommandFailed(read.into())).kind, ErrorKind::AuthRequired);
    }

    #[test]
    fn maps_codes_to_kinds() {
        for (code, kind) in [
            ("E155011", ErrorKind::OutOfDate),
            ("E160028", ErrorKind::OutOfDate),
            ("E170004", ErrorKind::OutOfDate),
            ("E170001", ErrorKind::AuthRequired),
            ("E215004", ErrorKind::AuthRequired),
            ("E230001", ErrorKind::CertUntrusted),
            ("E155007", ErrorKind::NotWorkingCopy),
            ("E155015", ErrorKind::Conflict),
            ("E999999", ErrorKind::Other),
        ] {
            assert_eq!(kind_for_code(code), kind);
        }
    }

    #[test]
    fn non_command_errors_have_their_own_kinds() {
        assert_eq!(CommandError::from(SvnError::Timeout).kind, ErrorKind::Timeout);
        assert_eq!(CommandError::from(SvnError::SvnNotFound).kind, ErrorKind::NotFound);
        assert_eq!(
            CommandError::from(SvnError::EmptyOutput("x".into())).kind,
            ErrorKind::EmptyOutput
        );
    }

    #[test]
    fn serializes_as_kind_code_message() {
        let error = CommandError::from(SvnError::CommandFailed("svn: E170001: auth".into()));
        let json = serde_json::to_value(&error).unwrap();
        assert_eq!(json["kind"], "auth_required");
        assert_eq!(json["code"], "E170001");
        assert_eq!(json["message"], "svn: E170001: auth");
    }

    #[test]
    fn cause_codes_win_over_connection_failure() {
        let cert = "svn: E170013: Unable to connect to a repository at URL 'https://h/r'\nsvn: E230001: Server SSL certificate verification failed: issuer is not trusted\n";
        let error = CommandError::from(SvnError::CommandFailed(cert.into()));
        assert_eq!(error.kind, ErrorKind::CertUntrusted);
        assert_eq!(error.code.as_deref(), Some("E230001"));
        let auth = "svn: E170013: Unable to connect to a repository at URL 'https://h/r'\nsvn: E215004: No more credentials or we tried too many times.\nAuthentication failed\n";
        let error = CommandError::from(SvnError::CommandFailed(auth.into()));
        assert_eq!(error.kind, ErrorKind::AuthRequired);
        assert_eq!(error.code.as_deref(), Some("E215004"));
    }

    #[test]
    fn new_kinds_serialize_snake_case_and_optional_fields_are_omitted() {
        for (error, kind) in [
            (SvnError::Cancelled, "cancelled"),
            (SvnError::Binary("b".into()), "binary"),
            (SvnError::DestNotEmpty("d".into()), "dest_not_empty"),
        ] {
            let json = serde_json::to_value(CommandError::from(error)).unwrap();
            assert_eq!(json["kind"], kind);
            assert!(json.get("realm").is_none() && json.get("cert").is_none());
        }
        let mut error = CommandError::from("x");
        error.realm = Some("<https://h:443> Repo".into());
        error.cert = Some(Box::new(CertInfo { host: "h".into(), ..CertInfo::default() }));
        let json = serde_json::to_value(&error).unwrap();
        assert_eq!(json["realm"], "<https://h:443> Repo");
        assert_eq!(json["cert"]["host"], "h");
    }

    #[test]
    fn plain_text_without_code_is_kept() {
        let (code, message) = parse_stderr("something odd\n");
        assert!(code.is_none());
        assert_eq!(message, "something odd");
    }
}
