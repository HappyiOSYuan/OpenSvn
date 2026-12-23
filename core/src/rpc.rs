// opensvn-core RPC: line-delimited JSON over standard input / output.
//
// Start: `opensvn-core --config-dir <dir>`. Electron passes `app.getPath('userData')`;
// settings, workspaces, commit-message history and trusted certificates live there.
//
// Standard input, one request per line:
//   {"id": 7, "method": "svn_status", "params": {"path": "/work/wc"}}
// `params` keys are the camelCase names the frontend sends (`sinceDays`, ...).
//
// Standard output, one message per line (nothing else is ever written there):
//   {"id": 7, "ok": <result>}                  success (`null` for unit results)
//   {"id": 7, "err": <CommandError>}           failure: `{kind, code, message, realm?, cert?}`
//   {"event": "svn-progress", "payload": {…}}  event; also `svn-install-log`, `svn-install-finished`,
//                                              `svn-transfer` (exact commit / update progress, see svn/transfer.rs),
//                                              `wc-status-delta` (see watch.rs; after `wc_watch`)
// An unknown method fails with `{kind: "other", message: "unknown method …"}`.
//
// Every request runs in its own task, so a long `svn_update` / `svn_checkout` does not
// block others and `svn_cancel` takes effect while it runs. Replies and events go
// through one writer task, which keeps each message on its own line.
// Logs go to standard error. When standard input closes (the parent is gone) running
// cancellable operations are cancelled and the process exits.

use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::sync::mpsc::{unbounded_channel, UnboundedSender};

use crate::commands;
use crate::svn::error::CommandError;
use crate::svn::executor::cancel_op;
use crate::watch::WatchHub;

/// What a command needs from its host: the config directory and an event sink.
#[derive(Clone)]
pub struct Ctx {
    pub config_dir: PathBuf,
    out: UnboundedSender<String>,
    /// The working copies being watched for file changes.
    pub watch: Arc<WatchHub>,
}

impl Ctx {
    /// Queue an event line. Returns false when the writer is gone.
    pub fn emit<T: Serialize>(&self, event: &str, payload: T) -> bool {
        let line = json!({ "event": event, "payload": payload }).to_string();
        self.out.send(line).is_ok()
    }

    /// A context whose events and replies land in the returned receiver (tests).
    #[cfg(test)]
    pub(crate) fn for_test(config_dir: PathBuf) -> (Ctx, tokio::sync::mpsc::UnboundedReceiver<String>) {
        let (tx, rx) = unbounded_channel();
        (Ctx { config_dir, out: tx, watch: Arc::new(WatchHub::default()) }, rx)
    }

    fn reply(&self, id: u64, result: Result<Value, CommandError>) {
        let message = match result {
            Ok(ok) => json!({ "id": id, "ok": ok }),
            Err(err) => json!({ "id": id, "err": err }),
        };
        let _ = self.out.send(message.to_string());
    }
}

#[derive(Deserialize)]
struct Request {
    id: u64,
    method: String,
    #[serde(default)]
    params: Value,
}

fn bad_params(e: serde_json::Error) -> CommandError {
    CommandError::other(tr!("参数无效：{detail}", detail = e))
}

fn decode<T: DeserializeOwned>(params: Value) -> Result<T, CommandError> {
    // A missing `params` arrives as null; treat it as an empty object.
    let params = if params.is_null() { json!({}) } else { params };
    serde_json::from_value(params).map_err(bad_params)
}

fn encode<T: Serialize>(result: Result<T, CommandError>) -> Result<Value, CommandError> {
    result.and_then(|v| serde_json::to_value(v).map_err(|e| CommandError::other(e.to_string())))
}

/// Decode `params` into an anonymous camelCase struct with the listed fields.
macro_rules! args {
    ($params:expr, { $($field:ident : $ty:ty),* $(,)? }) => {{
        #[derive(Deserialize)]
        #[serde(rename_all = "camelCase")]
        struct Args { $($field: $ty),* }
        decode::<Args>($params)?
    }};
}

pub(crate) async fn dispatch(ctx: &Ctx, method: &str, p: Value) -> Result<Value, CommandError> {
    match method {
        "set_lang" => {
            let a = args!(p, { lang: String });
            crate::i18n::set_lang(&a.lang);
            Ok(Value::Null)
        }
        "svn_detect" => encode(commands::svn_detect(ctx).await),
        "svn_set_custom_path" => {
            let a = args!(p, { path: String });
            encode(commands::svn_set_custom_path(ctx, a.path).await)
        }
        "svn_install_brew" => encode(commands::svn_install_brew(ctx).await),
        "svn_status" => {
            let a = args!(p, { path: String });
            encode(commands::svn_status(ctx, a.path).await)
        }
        "svn_status_cached" => {
            let a = args!(p, { path: String });
            encode(commands::svn_status_cached(ctx, a.path))
        }
        "svn_status_fast" => {
            let a = args!(p, { path: String });
            encode(commands::svn_status_fast(a.path).await)
        }
        "wc_watch" => {
            let a = args!(p, { path: String });
            encode(commands::wc_watch(ctx, a.path))
        }
        "wc_unwatch" => {
            let a = args!(p, { path: String });
            encode(commands::wc_unwatch(ctx, a.path))
        }
        "svn_info" => {
            let a = args!(p, { path: String });
            encode(commands::svn_info(ctx, a.path).await)
        }
        "svn_diff" => {
            let a = args!(p, {
                path: String,
                file: String,
                revision: Option<u64>,
                force: bool,
                base_url: Option<String>,
                credentials: Option<crate::svn::net::Credentials>,
                options: Option<crate::svn::diffplus::DiffOptions>
            });
            encode(commands::svn_diff(ctx, a.path, a.file, a.revision, a.force, a.base_url, a.credentials, a.options).await)
        }
        "svn_diff_stats" => {
            let a = args!(p, { path: String });
            encode(commands::svn_diff_stats(a.path).await)
        }
        "svn_precommit_check" => {
            let a = args!(p, { path: String, files: Vec<String> });
            encode(commands::svn_precommit_check(a.path, a.files).await)
        }
        "svn_revert" => {
            let a = args!(p, { path: String, files: Vec<String>, skip_snapshot: Option<bool> });
            encode(commands::svn_revert(ctx, a.path, a.files, a.skip_snapshot.unwrap_or(false)).await)
        }
        "svn_add" => {
            let a = args!(p, { path: String, files: Vec<String> });
            encode(commands::svn_add(a.path, a.files).await)
        }
        "svn_cleanup" => {
            let a = args!(p, { path: String });
            encode(commands::svn_cleanup(a.path).await)
        }
        "svn_delete_unversioned" => {
            let a = args!(p, { path: String, files: Vec<String>, skip_snapshot: Option<bool> });
            encode(commands::svn_delete_unversioned(ctx, a.path, a.files, a.skip_snapshot.unwrap_or(false)).await)
        }
        "svn_conflict_detail" => {
            let a = args!(p, { path: String, file: String });
            encode(commands::svn_conflict_detail(a.path, a.file).await)
        }
        "svn_resolve_blocks" => {
            let a = args!(p, {
                path: String,
                file: String,
                fingerprint: String,
                choices: Vec<crate::svn::conflict::ResolveChoice>,
                skip_snapshot: Option<bool>
            });
            encode(
                commands::svn_resolve_blocks(
                    ctx,
                    a.path,
                    a.file,
                    a.fingerprint,
                    a.choices,
                    a.skip_snapshot.unwrap_or(false),
                )
                .await,
            )
        }
        "svn_resolve" => {
            let a = args!(p, { path: String, files: Vec<String>, accept: String, skip_snapshot: Option<bool> });
            encode(commands::svn_resolve(ctx, a.path, a.files, a.accept, a.skip_snapshot.unwrap_or(false)).await)
        }
        "svn_resolve_prop" => {
            let a = args!(p, { path: String, target: String, name: String, value: String });
            encode(commands::svn_resolve_prop(a.path, a.target, a.name, a.value).await)
        }
        "svn_resolve_tree" => {
            let a = args!(p, { path: String, file: String, choice: String, skip_snapshot: Option<bool> });
            encode(commands::svn_resolve_tree(ctx, a.path, a.file, a.choice, a.skip_snapshot.unwrap_or(false)).await)
        }
        "svn_update" => {
            let a = args!(p, {
                path: String,
                credentials: Option<crate::svn::net::Credentials>,
                skip_snapshot: Option<bool>,
                revision: Option<u64>
            });
            encode(commands::svn_update(ctx, a.path, a.credentials, a.skip_snapshot.unwrap_or(false), a.revision).await)
        }
        "update_preflight" => {
            let a = args!(p, { path: String, credentials: Option<crate::svn::net::Credentials> });
            encode(commands::update_preflight(ctx, a.path, a.credentials).await)
        }
        "update_preflight_diff" => {
            let a = args!(p, {
                path: String,
                target: String,
                side: String,
                revision: Option<u64>,
                credentials: Option<crate::svn::net::Credentials>
            });
            encode(commands::update_preflight_diff(ctx, a.path, a.target, a.side, a.revision, a.credentials).await)
        }
        "svn_update_with_choices" => {
            let a = args!(p, {
                path: String,
                revision: u64,
                choices: std::collections::BTreeMap<String, String>,
                credentials: Option<crate::svn::net::Credentials>,
                skip_snapshot: Option<bool>
            });
            encode(
                commands::svn_update_with_choices(
                    ctx,
                    a.path,
                    a.revision,
                    a.choices,
                    a.credentials,
                    a.skip_snapshot.unwrap_or(false),
                )
                .await,
            )
        }
        "kept_local_list" => {
            let a = args!(p, { path: String });
            encode(commands::kept_local_list(ctx, a.path).await)
        }
        "svn_incoming_count" => {
            let a = args!(p, { path: String, credentials: Option<crate::svn::net::Credentials> });
            encode(commands::svn_incoming_count(ctx, a.path, a.credentials).await)
        }
        "svn_commit" => {
            let a = args!(p, {
                path: String,
                files: Vec<String>,
                message: String,
                changelist: Option<String>,
                credentials: Option<crate::svn::net::Credentials>
            });
            encode(commands::svn_commit(ctx, a.path, a.files, a.message, a.changelist, a.credentials).await)
        }
        "svn_message_history" => encode(commands::svn_message_history(ctx)),
        "svn_log" => {
            let a = args!(p, {
                path: String,
                limit: u32,
                before: Option<u64>,
                search: Option<String>,
                author: Option<String>,
                since_days: Option<u32>,
                target: Option<String>,
                start_date: Option<String>,
                end_date: Option<String>,
                credentials: Option<crate::svn::net::Credentials>
            });
            encode(
                commands::svn_log(
                    ctx, a.path, a.limit, a.before, a.search, a.author, a.since_days, a.target,
                    a.start_date, a.end_date, a.credentials,
                )
                .await,
            )
        }
        "svn_incoming_log" => {
            let a = args!(p, {
                path: String,
                target: Option<String>,
                credentials: Option<crate::svn::net::Credentials>
            });
            encode(commands::svn_incoming_log(ctx, a.path, a.target, a.credentials).await)
        }
        "svn_revision_files" => {
            let a = args!(p, {
                path: String,
                revision: u64,
                base_url: Option<String>,
                credentials: Option<crate::svn::net::Credentials>
            });
            encode(commands::svn_revision_files(ctx, a.path, a.revision, a.base_url, a.credentials).await)
        }
        "svn_blame" => {
            let a = args!(p, {
                path: String,
                file: String,
                revision: Option<u64>,
                base_url: Option<String>,
                credentials: Option<crate::svn::net::Credentials>
            });
            encode(commands::svn_blame(ctx, a.path, a.file, a.revision, a.base_url, a.credentials).await)
        }
        "svn_checkout" => {
            let a = args!(p, {
                url: String,
                dest: String,
                revision: Option<u64>,
                credentials: Option<crate::svn::net::Credentials>,
                depth: Option<String>
            });
            encode(commands::svn_checkout(ctx, a.url, a.dest, a.revision, a.credentials, a.depth).await)
        }
        "svn_cancel" => {
            let a = args!(p, { op: String });
            encode(commands::svn_cancel(a.op))
        }
        "svn_trust_cert" => {
            let a = args!(p, { host: String, fingerprint: String, permanent: bool });
            encode(commands::svn_trust_cert(ctx, a.host, a.fingerprint, a.permanent))
        }
        "svn_auth_list" => encode(commands::svn_auth_list().await),
        "svn_auth_remove" => {
            let a = args!(p, { realm: String, username: String });
            encode(commands::svn_auth_remove(a.realm, a.username).await)
        }
        "snapshot_list" => {
            let a = args!(p, { path: String });
            encode(commands::snapshot_list(ctx, a.path))
        }
        "snapshot_detail" => {
            let a = args!(p, { path: String, id: String });
            encode(commands::snapshot_detail(ctx, a.path, a.id).await)
        }
        "snapshot_preview" => {
            let a = args!(p, { path: String, id: String, file: String, mode: String });
            encode(commands::snapshot_preview(ctx, a.path, a.id, a.file, a.mode).await)
        }
        "snapshot_restore" => {
            let a = args!(p, {
                path: String,
                id: String,
                files: Vec<String>,
                choices: Option<std::collections::HashMap<String, String>>
            });
            encode(commands::snapshot_restore(ctx, a.path, a.id, a.files, a.choices.unwrap_or_default()).await)
        }
        "snapshot_undo_update" => {
            let a = args!(p, {
                path: String,
                id: String,
                credentials: Option<crate::svn::net::Credentials>
            });
            encode(commands::snapshot_undo_update(ctx, a.path, a.id, a.credentials).await)
        }
        "snapshot_delete" => {
            let a = args!(p, { path: String, id: String });
            encode(commands::snapshot_delete(ctx, a.path, a.id))
        }
        "snapshot_clear_all" => encode(commands::snapshot_clear_all(ctx)),
        "snapshot_usage" => encode(commands::snapshot_usage(ctx)),
        "stash_save" => {
            let a = args!(p, { path: String, name: String, files: Vec<String>, include_untracked: bool });
            encode(commands::stash_save(ctx, a.path, a.name, a.files, a.include_untracked).await)
        }
        "stash_list" => {
            let a = args!(p, { path: String });
            encode(commands::stash_list(ctx, a.path))
        }
        "stash_detail" => {
            let a = args!(p, { path: String, id: String });
            encode(commands::stash_detail(ctx, a.path, a.id).await)
        }
        "stash_preview" => {
            let a = args!(p, { path: String, id: String, file: String, mode: Option<String> });
            encode(commands::stash_preview(ctx, a.path, a.id, a.file, a.mode).await)
        }
        "stash_apply" => {
            let a = args!(p, {
                path: String,
                id: String,
                files: Vec<String>,
                choices: Option<std::collections::HashMap<String, String>>,
                drop: Option<bool>
            });
            encode(
                commands::stash_apply(
                    ctx,
                    a.path,
                    a.id,
                    a.files,
                    a.choices.unwrap_or_default(),
                    a.drop.unwrap_or(false),
                )
                .await,
            )
        }
        "stash_delete" => {
            let a = args!(p, { path: String, id: String });
            encode(commands::stash_delete(ctx, a.path, a.id))
        }
        "changelist_list" => {
            let a = args!(p, { path: String });
            encode(commands::changelist_list(ctx, a.path).await)
        }
        "changelist_create" => {
            let a = args!(p, { path: String, name: String });
            encode(commands::changelist_create(ctx, a.path, a.name).await)
        }
        "changelist_add" => {
            let a = args!(p, { path: String, name: String, files: Vec<String> });
            encode(commands::changelist_add(ctx, a.path, a.name, a.files).await)
        }
        "changelist_remove" => {
            let a = args!(p, { path: String, files: Vec<String> });
            encode(commands::changelist_remove(ctx, a.path, a.files).await)
        }
        "changelist_rename" => {
            let a = args!(p, { path: String, old: String, new: String });
            encode(commands::changelist_rename(ctx, a.path, a.old, a.new).await)
        }
        "changelist_delete" => {
            let a = args!(p, { path: String, name: String });
            encode(commands::changelist_delete(ctx, a.path, a.name).await)
        }
        "repo_layout" => {
            let a = args!(p, { path: String });
            encode(commands::repo_layout(a.path).await)
        }
        "repo_branches" => {
            let a = args!(p, { path: String, refresh: Option<bool>, credentials: Option<crate::svn::net::Credentials> });
            encode(commands::repo_branches(ctx, a.path, a.refresh.unwrap_or(false), a.credentials).await)
        }
        "repo_list" => {
            let a = args!(p, { url: String, rev: Option<u64>, credentials: Option<crate::svn::net::Credentials> });
            encode(commands::repo_list(ctx, a.url, a.rev, a.credentials).await)
        }
        "repo_rev_exists" => {
            let a = args!(p, { url: String, revision: u64, credentials: Option<crate::svn::net::Credentials> });
            encode(commands::repo_rev_exists(ctx, a.url, a.revision, a.credentials).await)
        }
        "branch_create" => {
            let a = decode::<commands::BranchCreateParams>(p)?;
            encode(commands::branch_create(ctx, a).await)
        }
        "svn_switch" => {
            let a = args!(p, {
                path: String,
                url: String,
                rev: Option<u64>,
                skip_snapshot: Option<bool>,
                credentials: Option<crate::svn::net::Credentials>
            });
            encode(commands::svn_switch(ctx, a.path, a.url, a.rev, a.skip_snapshot.unwrap_or(false), a.credentials).await)
        }
        "switch_undo" => {
            let a = args!(p, {
                path: String,
                snapshot_id: String,
                choices: Option<std::collections::HashMap<String, String>>,
                credentials: Option<crate::svn::net::Credentials>
            });
            encode(commands::switch_undo(ctx, a.path, a.snapshot_id, a.choices.unwrap_or_default(), a.credentials).await)
        }
        "merge_eligible" => {
            let a = args!(p, { path: String, source_url: String, credentials: Option<crate::svn::net::Credentials> });
            encode(commands::merge_eligible(ctx, a.path, a.source_url, a.credentials).await)
        }
        "merge_precheck" => {
            let a = args!(p, { path: String });
            encode(commands::merge_precheck(a.path).await)
        }
        "merge_preview" => {
            let a = args!(p, {
                path: String,
                source_url: String,
                revs: Option<Vec<u64>>,
                credentials: Option<crate::svn::net::Credentials>
            });
            encode(commands::merge_preview(ctx, a.path, a.source_url, a.revs.unwrap_or_default(), a.credentials).await)
        }
        "svn_merge" => {
            let a = args!(p, {
                path: String,
                source_url: String,
                revs: Option<Vec<u64>>,
                credentials: Option<crate::svn::net::Credentials>
            });
            encode(commands::svn_merge(ctx, a.path, a.source_url, a.revs.unwrap_or_default(), a.credentials).await)
        }
        "svn_revert_commits_precheck" => {
            let a = args!(p, { path: String, revisions: Vec<u64>, credentials: Option<crate::svn::net::Credentials> });
            encode(commands::svn_revert_commits_precheck(ctx, a.path, a.revisions, a.credentials).await)
        }
        "svn_revert_commits_preview" => {
            let a = args!(p, { path: String, revisions: Vec<u64>, credentials: Option<crate::svn::net::Credentials> });
            encode(commands::svn_revert_commits_preview(ctx, a.path, a.revisions, a.credentials).await)
        }
        "svn_revert_commits" => {
            let a = args!(p, { path: String, revisions: Vec<u64>, credentials: Option<crate::svn::net::Credentials> });
            encode(commands::svn_revert_commits(ctx, a.path, a.revisions, a.credentials).await)
        }
        "svn_restore_options" => {
            let a = args!(p, {
                path: String,
                target: String,
                revision: u64,
                credentials: Option<crate::svn::net::Credentials>
            });
            encode(commands::svn_restore_options(ctx, a.path, a.target, a.revision, a.credentials).await)
        }
        "svn_restore_to_revision" => {
            let a = args!(p, {
                path: String,
                target: String,
                revision: u64,
                mode: Option<String>,
                credentials: Option<crate::svn::net::Credentials>
            });
            encode(commands::svn_restore_to_revision(ctx, a.path, a.target, a.revision, a.mode, a.credentials).await)
        }
        "svn_restore_undo" => {
            let a = args!(p, { path: String, snapshot_id: String });
            encode(commands::svn_restore_undo(ctx, a.path, a.snapshot_id).await)
        }
        "svn_compare" => {
            let a = args!(p, {
                path: String,
                target: Option<String>,
                rev_a: u64,
                rev_b: crate::svn::rev_ops::Side,
                credentials: Option<crate::svn::net::Credentials>
            });
            encode(commands::svn_compare(ctx, a.path, a.target, a.rev_a, a.rev_b, a.credentials).await)
        }
        "svn_compare_file" => {
            let a = args!(p, {
                path: String,
                target: String,
                rev_a: u64,
                rev_b: crate::svn::rev_ops::Side,
                credentials: Option<crate::svn::net::Credentials>,
                options: Option<crate::svn::diffplus::DiffOptions>
            });
            encode(commands::svn_compare_file(ctx, a.path, a.target, a.rev_a, a.rev_b, a.credentials, a.options).await)
        }
        "svn_revert_hunk" => {
            let a = args!(p, { path: String, target: String, hunk: crate::diffplus_cmds::HunkRef });
            encode(crate::diffplus_cmds::svn_revert_hunk(ctx, a.path, a.target, a.hunk).await)
        }
        "svn_patch_create" => {
            let a = args!(p, {
                path: String,
                source: crate::svn::patch::PatchSource,
                git: bool,
                credentials: Option<crate::svn::net::Credentials>
            });
            encode(crate::diffplus_cmds::svn_patch_create(ctx, a.path, a.source, a.git, a.credentials).await)
        }
        "svn_patch_preview" => {
            let a = args!(p, { path: String, patch_file: String, strip: Option<u32>, reverse: Option<bool> });
            encode(crate::diffplus_cmds::svn_patch_preview(a.path, a.patch_file, a.strip, a.reverse.unwrap_or(false)).await)
        }
        "svn_patch_apply" => {
            let a = args!(p, { path: String, patch_file: String, strip: Option<u32>, reverse: Option<bool> });
            encode(crate::diffplus_cmds::svn_patch_apply(ctx, a.path, a.patch_file, a.strip, a.reverse.unwrap_or(false)).await)
        }
        "svn_patch_undo" => {
            let a = args!(p, { path: String, snapshot_id: String });
            encode(crate::diffplus_cmds::svn_patch_undo(ctx, a.path, a.snapshot_id).await)
        }
        "svn_patch_clean_rejects" => {
            let a = args!(p, { path: String, files: Vec<String> });
            encode(crate::diffplus_cmds::svn_patch_clean_rejects(a.path, a.files).await)
        }
        "ext_tools_detect" => encode(crate::diffplus_cmds::ext_tools_detect().await),
        "ext_tool_validate" => {
            let a = args!(p, { command: String, kind: String });
            encode(crate::diffplus_cmds::ext_tool_validate(a.command, a.kind))
        }
        "ext_tool_diff" => {
            let a = args!(p, {
                path: String,
                target: String,
                rev: Option<u64>,
                rev_a: Option<u64>,
                rev_b: Option<crate::svn::rev_ops::Side>,
                tool: Option<String>,
                credentials: Option<crate::svn::net::Credentials>
            });
            encode(crate::diffplus_cmds::ext_tool_diff(ctx, a.path, a.target, a.rev, a.rev_a, a.rev_b, a.tool, a.credentials).await)
        }
        "ext_tool_merge" => {
            let a = args!(p, { path: String, target: String, tool: Option<String> });
            encode(crate::diffplus_cmds::ext_tool_merge(ctx, a.path, a.target, a.tool).await)
        }
        "ext_tool_try" => {
            let a = args!(p, { command: String, kind: String });
            encode(crate::diffplus_cmds::ext_tool_try(a.command, a.kind).await)
        }
        "svn_resolve_working" => {
            let a = args!(p, { path: String, files: Vec<String> });
            encode(crate::diffplus_cmds::svn_resolve_working(ctx, a.path, a.files).await)
        }
        "svn_relocate_check" => {
            let a = args!(p, { path: String, new_url: String, credentials: Option<crate::svn::net::Credentials> });
            encode(commands::svn_relocate_check(ctx, a.path, a.new_url, a.credentials).await)
        }
        "svn_relocate" => {
            let a = args!(p, {
                path: String,
                new_url: String,
                others: Option<Vec<String>>,
                credentials: Option<crate::svn::net::Credentials>
            });
            encode(commands::svn_relocate(ctx, a.path, a.new_url, a.others.unwrap_or_default(), a.credentials).await)
        }
        "merge_undo" => {
            let a = args!(p, { path: String, snapshot_id: String });
            encode(commands::merge_undo(ctx, a.path, a.snapshot_id).await)
        }
        "wc_list_dir" => {
            let a = args!(p, { path: String, dir: String, show_ignored: Option<bool> });
            encode(commands::wc_list_dir(ctx, a.path, a.dir, a.show_ignored.unwrap_or(false)).await)
        }
        "wc_item_detail" => {
            let a = args!(p, { path: String, target: String });
            encode(commands::wc_item_detail(a.path, a.target).await)
        }
        "svn_lock" => {
            let a = args!(p, {
                path: String,
                targets: Vec<String>,
                comment: Option<String>,
                force: Option<bool>,
                credentials: Option<crate::svn::net::Credentials>
            });
            encode(
                commands::svn_lock(
                    ctx,
                    a.path,
                    a.targets,
                    a.comment.unwrap_or_default(),
                    a.force.unwrap_or(false),
                    a.credentials,
                )
                .await,
            )
        }
        "svn_unlock" => {
            let a = args!(p, {
                path: String,
                targets: Vec<String>,
                force: Option<bool>,
                credentials: Option<crate::svn::net::Credentials>
            });
            encode(commands::svn_unlock(ctx, a.path, a.targets, a.force.unwrap_or(false), a.credentials).await)
        }
        "svn_lock_info" => {
            let a = args!(p, { path: String, target: String, credentials: Option<crate::svn::net::Credentials> });
            encode(commands::svn_lock_info(ctx, a.path, a.target, a.credentials).await)
        }
        "svn_ignore" => {
            let a = args!(p, { path: String, targets: Vec<String>, mode: String });
            encode(commands::svn_ignore(ctx, a.path, a.targets, a.mode).await)
        }
        "svn_unignore" => {
            let a = args!(p, { path: String, target: String });
            encode(commands::svn_unignore(ctx, a.path, a.target).await)
        }
        "svn_ignore_preview" => {
            let a = args!(p, { path: String, targets: Vec<String>, mode: String });
            encode(commands::svn_ignore_preview(a.path, a.targets, a.mode).await)
        }
        "svn_move" => {
            let a = args!(p, { path: String, from: String, to: String });
            encode(commands::svn_move(ctx, a.path, a.from, a.to).await)
        }
        "svn_move_many" => {
            let a = args!(p, { path: String, sources: Vec<String>, dest_dir: String });
            encode(commands::svn_move_many(ctx, a.path, a.sources, a.dest_dir).await)
        }
        "svn_delete" => {
            let a = args!(p, { path: String, targets: Vec<String>, keep_local: Option<bool>, force: Option<bool> });
            encode(
                commands::svn_delete(ctx, a.path, a.targets, a.keep_local.unwrap_or(false), a.force.unwrap_or(false))
                    .await,
            )
        }
        "svn_file_op_undo" => {
            let a = args!(p, { path: String, snapshot_id: String });
            encode(commands::svn_file_op_undo(ctx, a.path, a.snapshot_id).await)
        }
        "svn_rename_candidates" => {
            let a = args!(p, { path: String });
            encode(commands::svn_rename_candidates(a.path).await)
        }
        "svn_fix_rename" => {
            let a = args!(p, { path: String, missing: String, untracked: String });
            encode(commands::svn_fix_rename(ctx, a.path, a.missing, a.untracked).await)
        }
        "svn_prop_set" => {
            let a = args!(p, { path: String, target: String, name: String, value: String });
            encode(commands::svn_prop_set(ctx, a.path, a.target, a.name, a.value).await)
        }
        "svn_prop_delete" => {
            let a = args!(p, { path: String, target: String, name: String });
            encode(commands::svn_prop_delete(ctx, a.path, a.target, a.name).await)
        }
        "settings_get" => encode(commands::settings_get(ctx)),
        "settings_set" => {
            let a = args!(p, { patch: Value });
            encode(commands::settings_set(ctx, a.patch).await)
        }
        "app_info" => encode(commands::app_info(ctx).await),
        "workspace_list" => encode(commands::workspace_list(ctx).await),
        "workspace_add" => {
            let a = args!(p, { path: String });
            encode(commands::workspace_add(ctx, a.path).await)
        }
        "workspace_trash" => {
            let a = args!(p, { path: String });
            encode(commands::workspace_trash(ctx, a.path).await)
        }
        "workspace_remove" => {
            let a = args!(p, { path: String });
            encode(commands::workspace_remove(ctx, a.path))
        }
        other => match crate::access::cmds::dispatch(ctx, other, p.clone()).await {
            Some(result) => result,
            None => match crate::repo_cmds::dispatch(ctx, other, p.clone()).await {
                Some(result) => result,
                None => match crate::extras::cmds::dispatch(ctx, other, p.clone()).await {
                    Some(result) => result,
                    None => match crate::server::api::dispatch(ctx, other, p).await {
                        Some(result) => result,
                        None => Err(CommandError::other(format!("unknown method {other}"))),
                    },
                },
            },
        },
    }
}

/// Methods that change the working copy; the working copy is their `path` parameter.
const WRITE_METHODS: [&str; 46] = [
    "svn_revert",
    "svn_add",
    "svn_cleanup",
    "svn_delete_unversioned",
    "svn_resolve_blocks",
    "svn_resolve",
    "svn_resolve_prop",
    "svn_resolve_tree",
    "svn_update",
    "svn_commit",
    "snapshot_restore",
    "snapshot_undo_update",
    "stash_save",
    "stash_apply",
    "changelist_add",
    "changelist_remove",
    "changelist_rename",
    "changelist_delete",
    "branch_create",
    "svn_switch",
    "switch_undo",
    "svn_merge",
    "merge_undo",
    "svn_revert_commits",
    "svn_restore_to_revision",
    "svn_restore_undo",
    "svn_relocate",
    "svn_lock",
    "svn_unlock",
    "svn_ignore",
    "svn_unignore",
    "svn_move",
    "svn_move_many",
    "svn_delete",
    "svn_file_op_undo",
    "svn_fix_rename",
    "svn_prop_set",
    "svn_prop_delete",
    "svn_revert_hunk",
    "svn_patch_apply",
    "svn_patch_undo",
    "svn_resolve_working",
    "svn_set_depth",
    "svn_copy_in_wc",
    "svn_upgrade",
    "svn_update_with_choices",
];

fn write_target(method: &str, params: &Value) -> Option<String> {
    WRITE_METHODS
        .contains(&method)
        .then(|| params.get("path").and_then(Value::as_str).map(str::to_string))
        .flatten()
}

/// The value of `--name value` or `--name=value`.
fn parse_arg(name: &str) -> Option<String> {
    let mut args = std::env::args().skip(1);
    while let Some(arg) = args.next() {
        if arg == name {
            return args.next();
        }
        if let Some(value) = arg.strip_prefix(name).and_then(|rest| rest.strip_prefix('=')) {
            return Some(value.to_string());
        }
    }
    None
}

/// Serve requests until standard input closes. Returns the process exit code.
pub async fn run() -> i32 {
    let Some(config_dir) = parse_arg("--config-dir").map(PathBuf::from) else {
        eprintln!("usage: opensvn-core --config-dir <dir>");
        return 2;
    };
    crate::i18n::set_lang(&parse_arg("--lang").unwrap_or_default());
    let (tx, mut rx) = unbounded_channel::<String>();
    let ctx = Ctx { config_dir, out: tx, watch: Arc::new(WatchHub::default()) };

    // Old snapshots go at start-up (retention days and space limit from the settings).
    let cleanup_dir = ctx.config_dir.clone();
    tokio::task::spawn_blocking(move || crate::snapshot::cleanup_all(&cleanup_dir));

    // An svnserve left over by a core that was killed is recognised by the record kept here.
    crate::server::svnserve::GLOBAL.set_record_dir(&ctx.config_dir);
    crate::server::spawn_scheduler(ctx.clone());
    tokio::task::spawn_blocking(crate::ext_tools::sweep_old_temp);
    tokio::task::spawn_blocking(crate::extras::preview::sweep_old_temp);
    {
        // The command log starts before the first svn call so that every call is recorded.
        let days = crate::svn::store::load_settings(&ctx.config_dir).cmdlog_retention_days;
        crate::extras::cmdlog::init(&ctx.config_dir, days);
    }

    tokio::spawn(async move {
        let mut stdout = tokio::io::stdout();
        while let Some(line) = rx.recv().await {
            if stdout.write_all(line.as_bytes()).await.is_err()
                || stdout.write_all(b"\n").await.is_err()
                || stdout.flush().await.is_err()
            {
                break;
            }
        }
    });

    let mut lines = BufReader::new(tokio::io::stdin()).lines();
    loop {
        match lines.next_line().await {
            Ok(Some(line)) => {
                if line.trim().is_empty() {
                    continue;
                }
                match serde_json::from_str::<Request>(&line) {
                    Ok(request) => {
                        let ctx = ctx.clone();
                        tokio::spawn(async move {
                            // The watcher stays quiet while our own write runs, then checks once.
                            let _write = write_target(&request.method, &request.params)
                                .map(|wc| ctx.watch.begin_write(&wc));
                            let result = dispatch(&ctx, &request.method, request.params).await;
                            ctx.reply(request.id, result);
                        });
                    }
                    Err(e) => eprintln!("opensvn-core: ignoring malformed request: {e}"),
                }
            }
            Ok(None) => break,
            Err(e) => {
                eprintln!("opensvn-core: stdin error: {e}");
                break;
            }
        }
    }

    ctx.watch.stop_all();
    crate::server::shutdown();
    crate::ext_tools::cleanup_temp();
    crate::extras::preview::cleanup_temp();
    // The parent is gone: stop running svn operations (their children are killed on drop).
    for op in ["checkout", "update", "restore", "undo_update", "stash", "switch", "undo_switch", "merge", "revert_commits", "restore_rev", "set_depth", "import", "export", "history_cache", "history_search"] {
        cancel_op(op);
    }
    crate::server::wait_cleanup().await;
    tokio::time::sleep(Duration::from_millis(300)).await;
    0
}
