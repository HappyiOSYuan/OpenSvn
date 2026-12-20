// Access and history (2.4.0): the working copy format, client certificates, svn+ssh, the history
// cache with search, and issue tracker links. OpenSvn original code.
//
// Everything that talks to a server goes through the executor and `NetSession`; the pieces here
// only add to the session (a temporary svn configuration directory, an ssh tunnel option) and to
// the error (kinds and details for the dialogs).

pub mod bugtraq;
pub mod clientcert;
pub mod cmds;
pub mod history;
pub mod sshconn;
pub mod wcformat;
#[cfg(test)]
mod tests;

use std::path::Path;
use std::sync::Arc;

use crate::svn::error::{CommandError, ErrorKind};
use crate::svn::net::NetSession;

/// Called when an svn failure is turned into a frontend error: adds the kind and details of the
/// failures that are about access (an old working copy, a refused ssh host or key).
pub fn annotate(error: &mut CommandError, text: &str) {
    wcformat::annotate(error, text);
    sshconn::annotate_svn_failure(error, text);
}

/// Add what a command to `url` needs to its session: the client certificate saved for the server
/// (as a temporary svn configuration directory), and the ssh program for svn+ssh.
pub fn decorate_session(session: &mut NetSession, config_dir: &Path, url: &str) {
    let original = clientcert::default_svn_config_dir();
    if let Some(cert) = clientcert::session_for(config_dir, url, original.as_deref()) {
        session.args.push("--config-dir".into());
        session.args.push(cert.dir.path().to_string_lossy().into_owned());
        session.temp_config = Some(Arc::new(cert.dir));
        session.client_cert_server = Some(cert.server);
    }
    if sshconn::parse_url(url).is_some() {
        let settings = crate::svn::store::load_settings(config_dir);
        if let Some(tunnel) = sshconn::tunnel_value(&settings.ssh_program, original.as_deref()) {
            session.args.push("--config-option".into());
            session.args.push(format!("config:tunnels:ssh={tunnel}"));
        }
    }
}

/// The checks that need the network or a process: does the server want a client certificate, did it
/// refuse the one it was given, and the host key of an unknown ssh host.
pub async fn refine_error(error: &mut CommandError, url: Option<&str>, session: Option<&NetSession>) {
    let https = url.is_some_and(|u| u.get(..8).is_some_and(|s| s.eq_ignore_ascii_case("https://")));
    let used = session.and_then(|s| s.client_cert_server.clone());
    if https {
        if let (Some(server), true) = (used.as_ref(), clientcert::is_handshake_refusal(&error.message)) {
            let reason = clientcert::rejection_reason(&error.message);
            error.kind = ErrorKind::ClientCertRejected;
            *error = std::mem::replace(error, CommandError::other("")).with_access(|a| {
                a.server = Some(server.clone());
                a.reject_reason = Some(reason.to_string());
                a.cert_expired = Some(reason == "expired");
            });
        } else if used.is_none() && error.kind == ErrorKind::AuthRequired && (error.message.contains("E170013") || error.message.contains("E215004")) {
            if let Some(server) = url.and_then(|u| clientcert::normalize_server(u).ok()) {
                if let Some((host, port)) = clientcert::host_port(&server) {
                    if clientcert::probe_async(host, port).await == clientcert::Probe::Required {
                        error.kind = ErrorKind::ClientCertRequired;
                        *error = std::mem::replace(error, CommandError::other("")).with_access(|a| a.server = Some(server));
                    }
                }
            }
        }
    }
    refine_ssh(error).await;
}

/// An ssh host that is unknown or changed, reported by svn without the key: ask the host for it.
async fn refine_ssh(error: &mut CommandError) {
    if !matches!(error.kind, ErrorKind::SshHostUnknown | ErrorKind::SshHostChanged) {
        return;
    }
    let Some(host) = error.access.as_ref().and_then(|a| a.ssh_host.clone()).filter(|h| !h.is_empty()) else { return };
    let port = error.access.as_ref().and_then(|a| a.ssh_port);
    let tools = sshconn::SshTools::system();
    if error.remote.as_ref().and_then(|r| r.fingerprint.as_ref()).is_none() {
        if let Ok(keys) = sshconn::scan_host(&tools, &host, port).await {
            let found = keys.into_iter().next().map(|k| k.fingerprint);
            *error = std::mem::replace(error, CommandError::other("")).with_remote(|r| r.fingerprint = found);
        }
    }
    if error.kind == ErrorKind::SshHostChanged {
        if let Some(old) = sshconn::known_fingerprints(&tools, &host, port).await.into_iter().next() {
            *error = std::mem::replace(error, CommandError::other("")).with_remote(|r| r.old_fingerprint = Some(old));
        }
    }
}
