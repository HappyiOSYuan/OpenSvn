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
    /// The revision is newer than the working copy, so reverting it has nothing to work on.
    NotInWorkingCopy,
    /// `svn relocate`: the new address is another repository (different UUID).
    UuidMismatch,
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
    /// Files: the file is locked in the repository by someone else (`owner`, `comment`).
    LockedByOther,
    /// Files: the lock token is no longer valid (the lock was broken, stolen or never existed).
    LockLost,
    /// Files: the delete would throw away local changes or untracked files (`items`); ask, then repeat with force.
    NeedsForce,
    /// Files: the name is covered by a wildcard line of svn:ignore (`patterns`), not an exact line.
    PatternMatch,
    /// Files: the move or rename target already exists.
    TargetExists,
    /// Files: a property value that svn or OpenSvn does not accept for that property.
    InvalidValue,
    /// Diff tools: the file changed after the diff was shown, so the change asked for no longer matches.
    StaleDiff,
    /// Patches: `svn patch` could not apply what was asked (a hunk that does not fit, no patch content).
    PatchFailed,
    /// External tools: the tool is not installed, or its program is gone.
    ToolNotFound,
    /// Checkout depth: the directory has local changes (`items`), so it cannot be excluded.
    HasLocalChanges,
    /// The working copy was made by an older svn (`wc_format`, `expected_format`, `svn_version`): `svn upgrade` first.
    WcTooOld,
    /// The working copy was made by a newer svn than the local one (`wc_format`, `svn_version`).
    WcTooNew,
    /// The server asks for a client certificate (`server`).
    ClientCertRequired,
    /// The server refused the client certificate (`server`, `reject_reason`, `cert_expired`).
    ClientCertRejected,
    /// The PKCS#12 file could not be opened with this passphrase.
    CertBadPassphrase,
    /// The PKCS#12 file (or .cer / .crt) holds no private key.
    CertNoKey,
    /// svn+ssh: there is no private key on this computer (`key_files` is empty).
    SshNoKey,
    /// svn+ssh: the private key has a passphrase and ssh-agent does not hold it.
    SshKeyLocked,
    /// Server management: `svnadmin load` refused a property value; loading again with
    /// property checks off (`bypassPropValidation`) may work.
    LoadPropInvalid,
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

/// One item of a `needs_force` error: a path and what would be lost there.
#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct ForceItem {
    pub path: String,
    /// `modified`, `added`, `conflicted`, `unversioned`, `ignored` or `props`.
    pub status: String,
}

/// What the file operations (locks, ignore, delete) put on top of kind and message;
/// flattened into the error object.
#[derive(Debug, Clone, Serialize, Default, PartialEq, Eq)]
pub struct FileExtra {
    /// `tool_not_found` of the terminal: the name of the one that is missing.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tool: Option<String>,
    /// `locked_by_other`: who holds the lock.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub owner: Option<String>,
    /// `locked_by_other`: the lock comment, when the server told.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub comment: Option<String>,
    /// The path (relative to the working copy) the error is about.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub target: Option<String>,
    /// `needs_force`: what a forced delete would lose.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub items: Vec<ForceItem>,
    /// `pattern_match`: the svn:ignore lines that match the name.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub patterns: Vec<String>,
    /// `tool_not_found` of the terminal: the terminals that can be used instead (ids).
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub candidates: Vec<String>,
}

/// What the access features (working copy format, client certificates, svn+ssh) put on top of kind
/// and message; flattened into the error object. Every field is omitted when it is not known.
#[derive(Debug, Clone, Serialize, Default, PartialEq, Eq)]
pub struct AccessExtra {
    /// `wc_too_old` / `wc_too_new` and a failed upgrade: the working copy's format number.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub wc_format: Option<u32>,
    /// The format the local svn works with (31 for svn 1.8 - 1.14).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub expected_format: Option<u32>,
    /// The svn versions that use `wc_format`, as text (`1.7`, `1.8 到 1.14`).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub wc_svn_version: Option<String>,
    /// The local svn (`1.14.5`).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub svn_version: Option<String>,
    /// A failed upgrade that only the svn that made the working copy can clean up first (E155004).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub needs_old_svn_cleanup: Option<bool>,
    /// The command to run with that old svn.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub old_svn_command: Option<String>,
    /// Client certificates: the server (`https://host:port`) the error is about.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub server: Option<String>,
    /// `client_cert_rejected`: `expired`, `unknown_ca`, `bad_certificate`, `revoked` or `other`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub reject_reason: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cert_expired: Option<bool>,
    /// svn+ssh: the host (and the user) of the address.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub ssh_host: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub ssh_user: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub ssh_port: Option<u16>,
    /// svn+ssh: the command that was run (to show and copy).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub ssh_command: Option<String>,
    /// svn+ssh: what ssh printed on standard error.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub ssh_output: Option<String>,
    /// svn+ssh: the private keys found on this computer.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub key_files: Vec<String>,
}

/// What every command returns on failure: `{ kind, code, message }`.
#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct CommandError {
    pub kind: ErrorKind,
    pub code: Option<String>,
    pub message: String,
    /// Only for `auth_required`: the authentication realm (or the URL host).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub realm: Option<Box<String>>,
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
    /// File operations: lock owner, items a forced delete would lose, matching ignore patterns.
    #[serde(flatten, skip_serializing_if = "Option::is_none")]
    pub file: Option<Box<FileExtra>>,
    /// Working copy format, client certificate and svn+ssh details.
    #[serde(flatten, skip_serializing_if = "Option::is_none")]
    pub access: Option<Box<AccessExtra>>,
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
    /// The file changed after its diff was shown (`stale_diff`).
    pub fn stale_diff(message: impl Into<String>) -> Self {
        CommandError::plain(ErrorKind::StaleDiff, None, message.into())
    }

    /// `svn patch` could not apply the patch or the one change (`patch_failed`).
    pub fn patch_failed(message: impl Into<String>) -> Self {
        CommandError::plain(ErrorKind::PatchFailed, None, message.into())
    }

    /// An external tool that is not installed or whose program is gone (`tool_not_found`).
    pub fn tool_not_found(message: impl Into<String>) -> Self {
        CommandError::plain(ErrorKind::ToolNotFound, None, message.into())
    }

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
            file: None,
            access: None,
        }
    }

    /// Add file-operation details (lock owner, items to confirm, patterns).
    pub fn with_file(mut self, change: impl FnOnce(&mut FileExtra)) -> Self {
        let mut extra = self.file.take().map(|b| *b).unwrap_or_default();
        change(&mut extra);
        self.file = Some(Box::new(extra));
        self
    }

    /// Add working copy format / client certificate / svn+ssh details.
    pub fn with_access(mut self, change: impl FnOnce(&mut AccessExtra)) -> Self {
        let mut extra = self.access.take().map(|b| *b).unwrap_or_default();
        change(&mut extra);
        self.access = Some(Box::new(extra));
        self
    }

    /// Add remote details (fingerprints, fix command, path).
    pub fn with_remote(mut self, change: impl FnOnce(&mut RemoteExtra)) -> Self {
        let mut extra = self.remote.take().map(|b| *b).unwrap_or_default();
        change(&mut extra);
        self.remote = Some(Box::new(extra));
        self
    }

    fn plain(kind: ErrorKind, code: Option<String>, message: String) -> Self {
        CommandError {
            kind,
            code,
            message,
            realm: None,
            cert: None,
            hook_output: None,
            snapshot_id: None,
            remote: None,
            file: None,
            access: None,
        }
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
        "E160035" | "W160035" => ErrorKind::LockedByOther,
        "E160037" | "E160038" | "E160040" | "W160038" | "W160040" => ErrorKind::LockLost,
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
    // The working copy format is decided before anything else: nothing else can work on it.
    for (wanted, kind) in [("E155036", ErrorKind::WcTooOld), ("E155021", ErrorKind::WcTooNew)] {
        if codes.iter().any(|c| c == wanted) {
            return (kind, Some(wanted.to_string()));
        }
    }
    // svnserve answers a write by an account without any write access with E170001
    // "Authorization failed" inside a failed commit: that is a refusal, not a login prompt.
    if text.contains("Commit failed") && text.contains("Authorization failed") && codes.iter().any(|c| c == "E170001") {
        return (ErrorKind::AuthzDenied, Some("E170001".to_string()));
    }
    if let Some(code) = codes.iter().find(|c| kind_for_code(c) == ErrorKind::CertUntrusted) {
        return (ErrorKind::CertUntrusted, Some(code.clone()));
    }
    // A read refused to an account the server has already accepted: a login would not help.
    if refused_after_login(text) {
        return (ErrorKind::AuthzDenied, Some("E170001".to_string()));
    }
    if let Some(code) = codes.iter().find(|c| kind_for_code(c) == ErrorKind::AuthRequired) {
        return (ErrorKind::AuthRequired, Some(code.clone()));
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

/// svnserve says exactly `Authorization failed` once it knows who is asking. Without credentials
/// (`Can't get username or password`) or with wrong ones (`Authentication error from server`) it
/// says something else; anything not recognised stays "login needed".
fn refused_after_login(text: &str) -> bool {
    text.lines().any(|l| l.trim_end() == "svn: E170001: Authorization failed")
        && !text.contains("Authentication error")
        // A refusal while still connecting is not one of the known shapes.
        && !all_codes(text).iter().any(|c| c == "E170013" || c == "E215004")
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

/// The code of a `svn: warning: W######: ...` line (svn lock / unlock report their per-file
/// failures as warnings).
fn warning_code_in_line(line: &str) -> Option<String> {
    let rest = line.trim_start().strip_prefix("svn: warning: ")?.strip_prefix('W')?;
    let digits: String = rest.chars().take_while(|c| c.is_ascii_digit()).collect();
    (digits.len() == 6).then(|| format!("W{digits}"))
}

/// All `E######` and `W######` codes in the text, in order.
pub fn all_codes_and_warnings(text: &str) -> Vec<String> {
    text.lines().filter_map(|l| code_in_line(l).or_else(|| warning_code_in_line(l))).collect()
}

/// The user name in svn's `... is already locked by user 'NAME' in filesystem ...`.
pub fn lock_owner_of(text: &str) -> Option<String> {
    let at = text.find("locked by user '")? + "locked by user '".len();
    let rest = &text[at..];
    let end = rest.find("' in filesystem").or_else(|| rest.find('\''))?;
    Some(rest[..end].to_string())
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
                crate::access::annotate(&mut error, &text);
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
            SvnError::NotInWorkingCopy(message) => {
                CommandError::plain(ErrorKind::NotInWorkingCopy, None, message)
            }
            SvnError::UuidMismatch(message) => CommandError::plain(ErrorKind::UuidMismatch, None, message),
            SvnError::PathNotFound(message) => {
                let (code, text) = parse_stderr(&message);
                CommandError::plain(ErrorKind::NotFound, code, text)
            }
            SvnError::Binary(message) => CommandError::plain(ErrorKind::Binary, None, message),
            SvnError::DestNotEmpty(message) => {
                CommandError::plain(ErrorKind::DestNotEmpty, None, message)
            }
            SvnError::Structured(error) => *error,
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
        error.realm = Some(Box::new("<https://h:443> Repo".into()));
        error.cert = Some(Box::new(CertInfo { host: "h".into(), ..CertInfo::default() }));
        let json = serde_json::to_value(&error).unwrap();
        assert_eq!(json["realm"], "<https://h:443> Repo");
        assert_eq!(json["cert"]["host"], "h");
    }

    #[test]
    fn lock_errors_have_their_own_kinds() {
        let other = "svn: warning: W160035: Path '/a.xlsx' is already locked by user 'bob' in filesystem '5ee4dc89'\nsvn: E200009: One or more locks could not be obtained\n";
        assert_eq!(all_codes_and_warnings(other), ["W160035", "E200009"]);
        assert_eq!(kind_for_code("W160035"), ErrorKind::LockedByOther);
        assert_eq!(kind_for_code("E160035"), ErrorKind::LockedByOther);
        assert_eq!(lock_owner_of(other).as_deref(), Some("bob"));
        assert_eq!(lock_owner_of("nothing about locks"), None);
        for code in ["W160040", "E160040", "E160037", "E160038"] {
            assert_eq!(kind_for_code(code), ErrorKind::LockLost, "{code}");
        }
        // A commit refused by a lock reports the E code.
        let commit = "svn: E160037: Cannot verify lock on path '/a.xlsx'; no matching lock-token available\n";
        assert_eq!(CommandError::from(SvnError::CommandFailed(commit.into())).kind, ErrorKind::LockLost);
    }

    #[test]
    fn file_operation_errors_serialize_their_details() {
        let locked = CommandError::with_kind(ErrorKind::LockedByOther, "locked").with_file(|f| {
            f.owner = Some("bob".into());
            f.comment = Some("editing".into());
            f.target = Some("a.xlsx".into());
        });
        let json = serde_json::to_value(&locked).unwrap();
        assert_eq!(json["kind"], "locked_by_other");
        assert_eq!((json["owner"].as_str(), json["comment"].as_str(), json["target"].as_str()), (Some("bob"), Some("editing"), Some("a.xlsx")));
        assert!(json.get("items").is_none() && json.get("patterns").is_none());

        let force = CommandError::with_kind(ErrorKind::NeedsForce, "x")
            .with_file(|f| f.items = vec![ForceItem { path: "a.txt".into(), status: "modified".into() }]);
        let json = serde_json::to_value(&force).unwrap();
        assert_eq!(json["kind"], "needs_force");
        assert_eq!(json["items"][0]["path"], "a.txt");
        assert_eq!(json["items"][0]["status"], "modified");
        assert!(json.get("owner").is_none());

        let pattern = CommandError::with_kind(ErrorKind::PatternMatch, "x").with_file(|f| f.patterns = vec!["*.log".into()]);
        assert_eq!(serde_json::to_value(&pattern).unwrap()["patterns"][0], "*.log");
        for (kind, name) in [
            (ErrorKind::LockLost, "lock_lost"),
            (ErrorKind::TargetExists, "target_exists"),
            (ErrorKind::InvalidValue, "invalid_value"),
            (ErrorKind::NotInWorkingCopy, "not_in_working_copy"),
            (ErrorKind::UuidMismatch, "uuid_mismatch"),
            (ErrorKind::StaleDiff, "stale_diff"),
            (ErrorKind::PatchFailed, "patch_failed"),
            (ErrorKind::ToolNotFound, "tool_not_found"),
            (ErrorKind::HasLocalChanges, "has_local_changes"),
        ] {
            assert_eq!(serde_json::to_value(CommandError::with_kind(kind, "m")).unwrap()["kind"], name);
        }
        // A structured error passes through the svn error type unchanged.
        let again = CommandError::from(SvnError::Structured(Box::new(locked.clone())));
        assert_eq!(again, locked);
    }

    #[test]
    fn diff_plus_errors_carry_their_kind_through_the_svn_error_type() {
        for (error, kind) in [
            (CommandError::stale_diff("改过了"), "stale_diff"),
            (CommandError::patch_failed("打不上"), "patch_failed"),
            (CommandError::tool_not_found("没装"), "tool_not_found"),
        ] {
            let again = CommandError::from(SvnError::Structured(Box::new(error.clone())));
            assert_eq!(again, error);
            let json = serde_json::to_value(&again).unwrap();
            assert_eq!(json["kind"], kind);
            assert!(json["code"].is_null());
        }
    }

    #[test]
    fn access_errors_have_their_own_kinds_and_details() {
        for (kind, name) in [
            (ErrorKind::WcTooOld, "wc_too_old"),
            (ErrorKind::WcTooNew, "wc_too_new"),
            (ErrorKind::ClientCertRequired, "client_cert_required"),
            (ErrorKind::ClientCertRejected, "client_cert_rejected"),
            (ErrorKind::CertBadPassphrase, "cert_bad_passphrase"),
            (ErrorKind::CertNoKey, "cert_no_key"),
            (ErrorKind::SshNoKey, "ssh_no_key"),
            (ErrorKind::SshKeyLocked, "ssh_key_locked"),
        ] {
            let json = serde_json::to_value(CommandError::with_kind(kind, "m")).unwrap();
            assert_eq!(json["kind"], name);
            // Nothing of the details shows when there are none.
            assert!(json.get("wc_format").is_none() && json.get("server").is_none() && json.get("key_files").is_none());
        }
        let detailed = CommandError::with_kind(ErrorKind::ClientCertRejected, "m").with_access(|a| {
            a.server = Some("https://h:443".into());
            a.reject_reason = Some("expired".into());
            a.cert_expired = Some(true);
        });
        let json = serde_json::to_value(&detailed).unwrap();
        assert_eq!((json["server"].as_str(), json["reject_reason"].as_str(), json["cert_expired"].as_bool()), (Some("https://h:443"), Some("expired"), Some(true)));
        // The details of remote errors and access errors sit side by side in one object.
        let both = detailed.with_remote(|r| r.path = Some("/x".into()));
        let json = serde_json::to_value(&both).unwrap();
        assert_eq!((json["path"].as_str(), json["server"].as_str()), (Some("/x"), Some("https://h:443")));
        // E155036 / E155021 beat every other code in the text.
        let both_codes = "svn: E170013: Unable to connect\nsvn: E155036: Please see the 'svn upgrade' command\n";
        assert_eq!(CommandError::from(SvnError::CommandFailed(both_codes.into())).kind, ErrorKind::WcTooOld);
    }

    #[test]
    fn plain_text_without_code_is_kept() {
        let (code, message) = parse_stderr("something odd\n");
        assert!(code.is_none());
        assert_eq!(message, "something odd");
    }
}
