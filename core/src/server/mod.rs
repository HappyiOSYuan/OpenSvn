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
//   hooks.rs     the "only administrators may merge" pre-commit hook and the hook chain
//   hook_files.rs   the files of `hooks/`: list, edit, check, back up, enable / disable
//   hook_rules.rs   commit rules refused by pre-commit (message, ticket, size, extensions)
//   hook_forms.rs   the nine hooks as forms: state, save, remove
//   hook_scripts.rs the check scripts behind the forms (hook_scripts_ps.rs: Windows)
//   hook_run.rs     trial runs, test notification, records
//   hook_message.rs the message shown after a successful commit (post-commit)
//   backup.rs    hotcopy backups, restore, the daily schedule
//   bulk_users.rs many accounts from pasted text or a CSV file
//   copy_perms.rs one repository's rules copied to other repositories
//   access.rs    what one account may do in every repository
//   notes.rs     short notes on accounts and repositories
//   verify.rs    `svnadmin verify` of repositories and backups
//   cron.rs      the scheduled backup installed on a remote server (script + the user's crontab)
//   dump.rs      `svnadmin dump` / `load`: streamed export and import
//   api.rs       the rpc methods
//   ssh.rs       remote nodes (second batch): SSH connection pool, host keys, secrets, `SshNode`
//   remote.rs    probe, root discovery, read-only svnserve status, install hints

pub mod access;
pub mod api;
pub mod authz;
pub mod autorun;
pub mod backup;
pub mod bulk_users;
pub mod config;
pub mod cron;
pub mod dump;
pub mod copy_perms;
pub mod env;
pub mod hook_defaults;
pub mod hook_files;
pub mod hook_forms;
pub mod hook_message;
pub mod hook_rules;
pub mod hook_run;
pub mod hook_scripts;
mod hook_scripts_ps;
pub mod hooks;
pub mod locate;
pub mod node;
pub mod notes;
pub mod remote;
pub mod repos;
pub mod ssh;
pub mod svnserve;
pub mod timeutil;
pub mod tools;
pub mod users;
pub mod verify;

// The tests run sh hooks and make symbolic links.
#[cfg(all(test, unix))]
mod hook_tests;
#[cfg(all(test, unix))]
mod hook_form_tests;
#[cfg(all(test, unix))]
mod cron_tests;
#[cfg(all(test, unix))]
mod dump_tests;
#[cfg(test)]
mod bulk_users_tests;
#[cfg(test)]
mod copy_perms_tests;
#[cfg(test)]
mod ssh_tests;
#[cfg(test)]
mod tests;

use std::time::{Duration, Instant};

use crate::rpc::Ctx;

/// Stop the svnserve OpenSvn started (the app is closing).
pub fn shutdown() {
    verify::cancel_all();
    cron::shutdown();
    dump::shutdown();
    svnserve::GLOBAL.shutdown();
}

/// How long closing waits for cancelled work to clean up (a dead SSH link must not hold the app).
const CLEANUP_LIMIT: Duration = Duration::from_secs(20);

/// After `shutdown`: wait until exports, imports and test runs have ended and removed what they
/// left half made. Returns at once when there is none.
pub async fn wait_cleanup() {
    let started = Instant::now();
    while !(dump::idle() && cron::idle()) && started.elapsed() < CLEANUP_LIMIT {
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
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
