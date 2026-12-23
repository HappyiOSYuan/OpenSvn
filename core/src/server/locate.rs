// Whether a refused operation came from a repository of this computer's node, so that the app can
// open its hooks page. Both the address and the script path have to point at the same repository.

use std::path::Path;

use super::env::Env;
use super::svnserve;
use crate::svn::branches::percent_decode;

fn is_this_computer(host: &str) -> bool {
    let host = host.to_ascii_lowercase();
    if ["127.0.0.1", "localhost", "[::1]"].contains(&host.as_str()) || svnserve::lan_addresses().contains(&host) {
        return true;
    }
    #[cfg(unix)]
    {
        let mut name = [0u8; 256];
        // SAFETY: the buffer is writable and its length is passed along.
        if unsafe { libc::gethostname(name.as_mut_ptr().cast(), name.len() - 1) } == 0 {
            let end = name.iter().position(|&b| b == 0).unwrap_or(0);
            return end > 0 && host.as_bytes().eq_ignore_ascii_case(&name[..end]);
        }
    }
    false
}

/// The repository name the address leads to on this node.
fn repo_of_url(env: &Env, url: &str) -> Option<String> {
    if let Some(path) = url.strip_prefix("file://") {
        let path = percent_decode(path);
        let rest = Path::new(&path).strip_prefix(env.root()).ok()?;
        return Some(rest.components().next()?.as_os_str().to_string_lossy().into_owned());
    }
    let rest = url.strip_prefix("svn://")?;
    let (authority, path) = rest.split_once('/')?;
    let authority = authority.rsplit('@').next()?;
    let (host, port) = match authority.rsplit_once(':') {
        Some((h, p)) if !p.contains(']') => (h, p.parse().ok()?),
        _ => (authority, 3690),
    };
    if port != env.cfg.port || !is_this_computer(host) {
        return None;
    }
    let first = percent_decode(path.split('/').next()?);
    (!first.is_empty()).then_some(first)
}

pub fn hook_repo(env: &Env, url: &str, script: &str) -> Option<String> {
    let repo = repo_of_url(env, url)?;
    let hooks = std::fs::canonicalize(env.repo_path(&repo).join("hooks")).ok()?;
    let parent = std::fs::canonicalize(Path::new(script).parent()?).ok()?;
    (hooks == parent).then_some(repo)
}
