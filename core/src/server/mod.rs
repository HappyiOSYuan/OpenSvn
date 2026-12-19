// OpenSvn original code. Server management (PLAN P3, first batch: the local node).
//
//   node.rs      the `Node` trait (files and commands of the managed machine) and the local node
//   config.rs    `server_nodes.json`: settings of the local node
//   tools.rs     finds svnadmin / svnserve / svnlook / svnmucc / svnauthz
//   svnserve.rs  the foreground svnserve process, the port probe, addresses
//   autorun.rs   launchd / sc / firewall text (generated, never executed)
//   repos.rs     repositories: list, create, delete (to the trash)
//   users.rs     passwd users and authz groups
//   authz.rs     authz parse, effective access, safe save, backups, protect-branch preset
//   hooks.rs     the "only administrators may merge" pre-commit hook
//   backup.rs    hotcopy backups, restore, the daily schedule
//   api.rs       the rpc methods
//   ssh.rs       remote nodes (second batch): SSH connection pool, host keys, secrets, `SshNode`
//   remote.rs    probe, root discovery, read-only svnserve status, install hints

pub mod api;
pub mod authz;
pub mod autorun;
pub mod backup;
pub mod config;
pub mod env;
pub mod hooks;
pub mod node;
pub mod remote;
pub mod repos;
pub mod ssh;
pub mod svnserve;
pub mod timeutil;
pub mod tools;
pub mod users;

#[cfg(test)]
mod ssh_tests;
#[cfg(test)]
mod tests;

use std::time::Duration;

use crate::rpc::Ctx;

/// Stop the svnserve OpenSvn started (the app is closing).
pub fn shutdown() {
    svnserve::GLOBAL.shutdown();
}

/// Check once a short while whether the daily backup is due; runs for as long as the core lives.
pub fn spawn_scheduler(ctx: Ctx) {
    tokio::spawn(async move {
        loop {
            tokio::time::sleep(Duration::from_secs(30)).await;
            let ctx = ctx.clone();
            let _ = tokio::task::spawn_blocking(move || api::scheduled_tick(&ctx)).await;
        }
    });
}
