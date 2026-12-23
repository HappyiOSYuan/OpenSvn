// OpenSvn original code. The rpc methods of server management. Parameters are camelCase like
// every other method; `node` is the node id (`local`, or `ssh-xxxxxxxx` for a remote node).

use std::sync::Arc;

use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

use super::authz::{self, ProtectParams, RuleEdit, SaveOptions};
use super::config::{self, NodePatch};
use super::env::Env;
use super::{
    access, autorun, backup, bulk_users, copy_perms, cron, dump, hook_files, hook_forms, hook_message, hook_rules, hook_run, hooks, notes, remote, repos, ssh,
    svnserve, timeutil, tools, users, verify,
};
use crate::rpc::Ctx;
use crate::svn::error::CommandError;

fn decode<T: DeserializeOwned>(params: Value) -> Result<T, CommandError> {
    let params = if params.is_null() { json!({}) } else { params };
    serde_json::from_value(params).map_err(|e| CommandError::other(tr!("参数无效：{e}", e)))
}

macro_rules! args {
    ($params:expr, { $($field:ident : $ty:ty),* $(,)? }) => {{
        #[derive(Deserialize)]
        #[serde(rename_all = "camelCase")]
        #[allow(dead_code)]
        struct Args { $($field: $ty),* }
        decode::<Args>($params)?
    }};
}

fn out<T: Serialize>(value: T) -> Result<Value, CommandError> {
    serde_json::to_value(value).map_err(|e| CommandError::other(e.to_string()))
}

async fn blocking<T, F>(f: F) -> Result<T, CommandError>
where
    F: FnOnce() -> Result<T, CommandError> + Send + 'static,
    T: Send + 'static,
{
    tokio::task::spawn_blocking(f)
        .await
        .map_err(|e| CommandError::other(tr!("后台任务失败：{e}", e)))?
}

/// The environment of a node. A remote node connects here (a blocking call: keep it off the async threads).
pub fn build_env(config_dir: &std::path::Path, node: &str) -> Result<Env, CommandError> {
    let cfg = config::get(config_dir, node)?;
    if cfg.is_ssh() {
        let ssh_node = ssh::SshNode::new(&cfg, config_dir);
        remote::remember_config_dir(&cfg.id, config_dir);
        ssh_node.ensure_connected()?;
        return Ok(Env::new(Arc::new(ssh_node), cfg));
    }
    Ok(Env::local(cfg))
}

async fn env_for(ctx: &Ctx, node: &str) -> Result<Env, CommandError> {
    let dir = ctx.config_dir.clone();
    let node = node.to_string();
    blocking(move || build_env(&dir, &node)).await
}

#[derive(Serialize)]
struct ProtectPreview {
    text: String,
    preview: authz::Preview,
    side_effects: Vec<String>,
}

#[derive(Serialize)]
struct EffectiveResult {
    user: Option<String>,
    repo: String,
    path: String,
    #[serde(flatten)]
    effective: authz::Effective,
}

#[derive(Serialize)]
struct Urls {
    local: String,
    lan: Vec<String>,
}

/// `None` when `method` is not a server-management method.
pub async fn dispatch(ctx: &Ctx, method: &str, p: Value) -> Option<Result<Value, CommandError>> {
    let known =
        ["server_", "repo_admin_", "users_", "user_", "authz_", "hook_", "backup_", "note_", "notes_", "repo_verify", "verify_", "repo_dump", "repo_load", "dump_"];
    if !known.iter().any(|prefix| method.starts_with(prefix)) {
        return None;
    }
    Some(run(ctx, method, p).await)
}

async fn run(ctx: &Ctx, method: &str, p: Value) -> Result<Value, CommandError> {
    let unknown = || CommandError::other(format!("unknown method {method}"));
    match method {
        "server_nodes" => {
            let dir = ctx.config_dir.clone();
            out(blocking(move || Ok(config::load(&dir))).await?)
        }
        "server_node_set" => {
            let a = args!(p, { node: String, patch: NodePatch, secret: Option<String> });
            let dir = ctx.config_dir.clone();
            out(blocking(move || remote::set_node(&dir, &a.node, &a.patch, a.secret.as_deref())).await?)
        }
        "server_node_add" => {
            let draft = decode::<config::SshDraft>(p)?;
            let dir = ctx.config_dir.clone();
            out(blocking(move || remote::add_node(&dir, &draft, &remote::RootSearch::USUAL)).await?)
        }
        "server_node_probe" => {
            let dir = ctx.config_dir.clone();
            let saved = p.get("node").and_then(Value::as_str).map(str::to_string);
            match saved {
                Some(id) => out(blocking(move || {
                    let cfg = config::get(&dir, &id)?;
                    if !cfg.is_ssh() {
                        return Err(CommandError::other(tr!("本机节点不需要检查 SSH 连接")));
                    }
                    Ok(remote::probe_node(&dir, &cfg, &remote::RootSearch::USUAL))
                })
                .await?),
                None => {
                    let draft = decode::<config::SshDraft>(p)?;
                    out(blocking(move || remote::probe_draft(&dir, &draft, &remote::RootSearch::USUAL)).await?)
                }
            }
        }
        "server_node_trust" => {
            let a = args!(p, { host: String, ssh_port: Option<u16>, algo: String, sha256: String });
            let dir = ctx.config_dir.clone();
            out(blocking(move || {
                let fp = crate::svn::error::Fingerprint { algo: a.algo, sha256: a.sha256 };
                ssh::trust_host(&dir, &a.host, a.ssh_port.unwrap_or(config::DEFAULT_SSH_PORT), &fp)?;
                Ok(json!({ "trusted": true }))
            })
            .await?)
        }
        "server_node_remove" => {
            let a = args!(p, { node: String });
            let dir = ctx.config_dir.clone();
            out(blocking(move || {
                remote::remove_node(&dir, &a.node)?;
                Ok(json!({ "removed": true }))
            })
            .await?)
        }
        "server_tools" => {
            let a = args!(p, { refresh: Option<bool>, node: Option<String> });
            let dir = ctx.config_dir.clone();
            out(blocking(move || {
                let id = a.node.as_deref().unwrap_or(config::LOCAL_ID);
                if config::get(&dir, id)?.is_ssh() {
                    let env = build_env(&dir, id)?;
                    return Ok(tools::report(env.node.as_ref(), a.refresh.unwrap_or(false)));
                }
                let node = super::node::LocalNode::new();
                if let Ok(cfg) = config::get(&dir, config::LOCAL_ID) {
                    tools::set_search_dir(&cfg.tools_dir);
                }
                Ok(tools::report(&node, a.refresh.unwrap_or(false)))
            })
            .await?)
        }
        "server_status" => {
            let a = args!(p, { node: String });
            let env = env_for(ctx, &a.node).await?;
            out(blocking(move || {
                if env.node.is_local() {
                    Ok(svnserve::GLOBAL.status(&env))
                } else {
                    Ok(remote::status(&env))
                }
            })
            .await?)
        }
        "server_start" => {
            let a = args!(p, { node: String });
            let env = env_for(ctx, &a.node).await?;
            out(blocking(move || {
                if !env.node.is_local() {
                    return Err(remote::remote_managed());
                }
                svnserve::GLOBAL.start(&env)
            })
            .await?)
        }
        "server_stop" => {
            let a = args!(p, { node: String });
            let env = env_for(ctx, &a.node).await?;
            out(blocking(move || {
                if !env.node.is_local() {
                    return Err(remote::remote_managed());
                }
                svnserve::GLOBAL.stop(&env)
            })
            .await?)
        }
        "server_autostart" => {
            let a = args!(p, { node: String });
            let env = env_for(ctx, &a.node).await?;
            out(blocking(move || {
                if !env.node.is_local() {
                    return Err(remote::remote_managed());
                }
                let svnserve = tools::require(env.node.as_ref(), "svnserve")?;
                Ok(autorun::autostart_here(&svnserve.path, &env.cfg.root, env.cfg.port, env.cfg.listen_host()))
            })
            .await?)
        }
        "server_firewall" => {
            let a = args!(p, { node: String });
            let env = env_for(ctx, &a.node).await?;
            out(blocking(move || {
                if !env.node.is_local() {
                    return Err(remote::remote_managed());
                }
                let svnserve = tools::find(env.node.as_ref(), "svnserve", false).map(|t| t.path).unwrap_or_default();
                Ok(autorun::firewall(autorun::current_platform(), &svnserve, env.cfg.port))
            })
            .await?)
        }

        "repo_admin_list" => {
            let a = args!(p, { node: String });
            let env = env_for(ctx, &a.node).await?;
            out(blocking(move || repos::list(&env)).await?)
        }
        "repo_admin_info" => {
            let a = args!(p, { node: String, name: String });
            let env = env_for(ctx, &a.node).await?;
            out(blocking(move || repos::info(&env, &a.name)).await?)
        }
        "repo_admin_tree" => {
            let a = args!(p, { node: String, repo: String, path: Option<String> });
            let env = env_for(ctx, &a.node).await?;
            out(blocking(move || repos::tree(&env, &a.repo, a.path.as_deref().unwrap_or("/"))).await?)
        }
        "repo_admin_path_kinds" => {
            let a = args!(p, { node: String, repo: String, paths: Vec<String> });
            let env = env_for(ctx, &a.node).await?;
            out(blocking(move || repos::path_kinds(&env, &a.repo, &a.paths)).await?)
        }
        "repo_admin_create" => {
            let a = args!(p, { node: String, name: String, standard_layout: Option<bool> });
            let env = env_for(ctx, &a.node).await?;
            out(blocking(move || repos::create(&env, &a.name, a.standard_layout.unwrap_or(false))).await?)
        }
        "repo_admin_delete" => {
            let a = args!(p, { node: String, name: String, confirm: String, backup_first: Option<bool> });
            let env = env_for(ctx, &a.node).await?;
            out(blocking(move || repos::delete(&env, &a.name, &a.confirm, a.backup_first.unwrap_or(true))).await?)
        }
        "repo_admin_url" => {
            let a = args!(p, { node: String, name: String });
            let env = env_for(ctx, &a.node).await?;
            out(blocking(move || {
                repos::require_repo(&env, &a.name)?;
                if !env.node.is_local() {
                    return Ok(Urls { local: remote::repo_url(&env.cfg, &a.name), lan: vec![] });
                }
                let status = svnserve::GLOBAL.status(&env);
                let (local, lan) = svnserve::repo_urls(&status, &a.name);
                Ok(Urls { local, lan })
            })
            .await?)
        }

        "users_list" => {
            let a = args!(p, { node: String });
            let env = env_for(ctx, &a.node).await?;
            out(blocking(move || users::overview(&env)).await?)
        }
        "users_add" => {
            let a = args!(p, { node: String, name: String, password: Option<String> });
            let env = env_for(ctx, &a.node).await?;
            out(blocking(move || users::add_user(&env, &a.name, a.password.as_deref())).await?)
        }
        "users_reset_password" => {
            let a = args!(p, { node: String, name: String, password: Option<String> });
            let env = env_for(ctx, &a.node).await?;
            out(blocking(move || users::reset_password(&env, &a.name, a.password.as_deref())).await?)
        }
        "users_remove" => {
            let a = args!(p, { node: String, name: String });
            let env = env_for(ctx, &a.node).await?;
            out(blocking(move || users::remove_user(&env, &a.name)).await?)
        }
        "users_group_add" => {
            let a = args!(p, { node: String, name: String });
            let env = env_for(ctx, &a.node).await?;
            out(blocking(move || users::add_group(&env, &a.name)).await?)
        }
        "users_group_remove" => {
            let a = args!(p, { node: String, name: String });
            let env = env_for(ctx, &a.node).await?;
            out(blocking(move || users::remove_group(&env, &a.name)).await?)
        }
        "users_group_set_members" => {
            let a = args!(p, { node: String, name: String, members: Vec<String> });
            let env = env_for(ctx, &a.node).await?;
            out(blocking(move || users::set_members(&env, &a.name, &a.members)).await?)
        }

        "users_import_preview" => {
            let a = args!(p, { node: String, text: String });
            let env = env_for(ctx, &a.node).await?;
            out(blocking(move || bulk_users::preview(&env, &a.text)).await?)
        }
        "users_import_apply" => {
            let a = decode::<bulk_users::ApplyParams>(p)?;
            let env = env_for(ctx, &a.node).await?;
            out(blocking(move || bulk_users::apply(&env, &a)).await?)
        }
        "authz_copy_preview" => {
            let a = decode::<copy_perms::CopyParams>(p)?;
            let env = env_for(ctx, &a.node).await?;
            out(blocking(move || copy_perms::preview(&env, &a)).await?)
        }
        "authz_copy_apply" => {
            let a = decode::<copy_perms::CopyParams>(p)?;
            let env = env_for(ctx, &a.node).await?;
            out(blocking(move || copy_perms::apply(&env, &a)).await?)
        }

        "user_disable" => {
            let a = args!(p, { node: String, name: String });
            let env = env_for(ctx, &a.node).await?;
            out(blocking(move || users::disable(&env, &a.name)).await?)
        }
        "user_enable" => {
            let a = args!(p, { node: String, name: String });
            let env = env_for(ctx, &a.node).await?;
            out(blocking(move || users::enable(&env, &a.name)).await?)
        }
        "user_access" => {
            let a = args!(p, { node: String, name: String });
            let env = env_for(ctx, &a.node).await?;
            out(blocking(move || access::user_access(&env, &a.name)).await?)
        }
        "notes_get" => {
            let a = args!(p, { node: String });
            let env = env_for(ctx, &a.node).await?;
            out(blocking(move || notes::get(&env)).await?)
        }
        "note_set" => {
            let a = args!(p, { node: String, kind: notes::Kind, name: String, text: String });
            let env = env_for(ctx, &a.node).await?;
            out(blocking(move || notes::set(&env, a.kind, &a.name, &a.text)).await?)
        }
        "repo_verify" => {
            let a = args!(p, { node: String, repo: String });
            let env = env_for(ctx, &a.node).await?;
            let ctx = ctx.clone();
            out(blocking(move || {
                verify::repository(&env, &a.repo, &mut |progress| {
                    let _ = ctx.emit("verify-progress", progress);
                })
            })
            .await?)
        }
        "backup_verify" => {
            let a = args!(p, { node: String, repo: String, id: String });
            let env = env_for(ctx, &a.node).await?;
            let ctx = ctx.clone();
            out(blocking(move || {
                verify::backup(&env, &a.repo, &a.id, &mut |progress| {
                    let _ = ctx.emit("verify-progress", progress);
                })
            })
            .await?)
        }
        "verify_cancel" => {
            let a = args!(p, { node: String, repo: String });
            let env = env_for(ctx, &a.node).await?;
            out(json!({ "cancelled": verify::cancel(&env, &a.repo) }))
        }
        "verify_status" => {
            let a = args!(p, { node: String });
            let env = env_for(ctx, &a.node).await?;
            out(blocking(move || verify::status(&env)).await?)
        }

        "authz_get" => {
            let a = args!(p, { node: String });
            let env = env_for(ctx, &a.node).await?;
            out(blocking(move || authz::get(&env)).await?)
        }
        "authz_parse" => {
            let a = args!(p, { text: String });
            out(authz::parse(&a.text))
        }
        "authz_preview" => {
            let a = args!(p, { node: String, text: String, base_sha256: Option<String> });
            let env = env_for(ctx, &a.node).await?;
            out(blocking(move || authz::preview(&env, &a.text, a.base_sha256.as_deref())).await?)
        }
        "authz_save" => {
            let a = args!(p, { node: String, text: String, base_sha256: Option<String> });
            let env = env_for(ctx, &a.node).await?;
            out(blocking(move || {
                authz::save_text(&env, &a.text, SaveOptions { base_sha: a.base_sha256.as_deref(), check_lockout: true })
            })
            .await?)
        }
        "authz_backups" => {
            let a = args!(p, { node: String });
            let env = env_for(ctx, &a.node).await?;
            out(blocking(move || authz::backups(&env)).await?)
        }
        "authz_backup_text" => {
            let a = args!(p, { node: String, id: String });
            let env = env_for(ctx, &a.node).await?;
            out(blocking(move || authz::backup_text(&env, &a.id)).await?)
        }
        "authz_rollback" => {
            let a = args!(p, { node: String, id: String, base_sha256: Option<String> });
            let env = env_for(ctx, &a.node).await?;
            out(blocking(move || authz::rollback(&env, &a.id, a.base_sha256.as_deref())).await?)
        }
        "authz_effective" => {
            let a = args!(p, { node: String, user: Option<String>, repo: Option<String>, path: String });
            let env = env_for(ctx, &a.node).await?;
            out(blocking(move || {
                let (text, _) = authz::read_current(&env)?;
                let parsed = authz::parse(&text);
                let repo = a.repo.unwrap_or_default();
                let effective = authz::effective(&parsed, a.user.as_deref(), &repo, &a.path);
                Ok(EffectiveResult { user: a.user, repo, path: a.path, effective })
            })
            .await?)
        }
        "authz_apply_edits" => {
            let a = args!(p, { node: String, edits: Vec<RuleEdit>, base_text: Option<String> });
            let env = env_for(ctx, &a.node).await?;
            out(blocking(move || {
                let base = match a.base_text {
                    Some(t) => t,
                    None => authz::read_current(&env)?.0,
                };
                authz::apply_edits(&base, &a.edits)
            })
            .await?)
        }
        "authz_move_to_repo" => {
            let a = args!(p, { text: String, repo: String, path: String });
            out(authz::move_to_repo(&a.text, &a.repo, &a.path)?)
        }
        "authz_protect_preview" => {
            #[derive(Deserialize)]
            #[serde(rename_all = "camelCase")]
            struct Args {
                node: String,
                repo: Option<String>,
                target: String,
                admin_group: String,
                #[serde(default)]
                writable: Vec<String>,
                #[serde(default)]
                restricted_groups: Vec<String>,
                base_text: Option<String>,
                base_sha256: Option<String>,
            }
            let a = decode::<Args>(p)?;
            let env = env_for(ctx, &a.node).await?;
            out(blocking(move || {
                let base = match a.base_text {
                    Some(t) => t,
                    None => {
                        let (t, exists) = authz::read_current(&env)?;
                        if exists {
                            t
                        } else {
                            authz::DEFAULT_AUTHZ.to_string()
                        }
                    }
                };
                let params = ProtectParams {
                    repo: a.repo,
                    target: a.target,
                    admin_group: a.admin_group,
                    writable: a.writable,
                    restricted_groups: a.restricted_groups,
                };
                let text = authz::protect_text(&base, &params)?;
                let preview = authz::preview(&env, &text, a.base_sha256.as_deref())?;
                Ok(ProtectPreview { text, preview, side_effects: authz::protect_side_effects().to_vec() })
            })
            .await?)
        }

        "hook_forms_get" => {
            let a = args!(p, { node: String, repo: String });
            let env = env_for(ctx, &a.node).await?;
            out(blocking(move || hook_forms::get(&env, &a.repo)).await?)
        }
        "hook_form_save" => {
            let a = args!(p, { node: String, repo: String, hook: String, config: Value, confirm_overwrite: Option<bool> });
            let env = env_for(ctx, &a.node).await?;
            out(blocking(move || hook_forms::save(&env, &a.repo, &a.hook, &a.config, a.confirm_overwrite.unwrap_or(false))).await?)
        }
        "hook_form_remove" => {
            let a = args!(p, { node: String, repo: String, hook: String, confirm_overwrite: Option<bool> });
            let env = env_for(ctx, &a.node).await?;
            out(blocking(move || hook_forms::remove(&env, &a.repo, &a.hook, a.confirm_overwrite.unwrap_or(false))).await?)
        }
        "hook_try" => {
            let a = args!(p.clone(), { node: String, repo: String });
            let input = decode::<hook_run::TryInput>(p)?;
            let env = env_for(ctx, &a.node).await?;
            out(blocking(move || hook_run::try_op(&env, &a.repo, input)).await?)
        }
        "hook_notify_test" => {
            let a = args!(p, { node: String, repo: String, url: String });
            let env = env_for(ctx, &a.node).await?;
            out(blocking(move || hook_run::notify_test(&env, &a.repo, &a.url)).await?)
        }
        "hook_log_read" => {
            let a = args!(p, { node: String, repo: String, hook: String, limit: usize });
            let env = env_for(ctx, &a.node).await?;
            out(blocking(move || hook_run::log_read(&env, &a.repo, &a.hook, a.limit)).await?)
        }
        "hook_status" => {
            let a = args!(p, { node: String, repo: String });
            let env = env_for(ctx, &a.node).await?;
            out(blocking(move || hooks::status(&env, &a.repo)).await?)
        }
        "hook_preview" => {
            let a = args!(p, { node: String, repo: String, config: hooks::HookConfig });
            let env = env_for(ctx, &a.node).await?;
            out(blocking(move || hooks::preview(&env, &a.repo, &a.config)).await?)
        }
        "hook_install" => {
            let a = args!(p, { node: String, repo: String, config: hooks::HookConfig });
            let env = env_for(ctx, &a.node).await?;
            out(blocking(move || hooks::install(&env, &a.repo, &a.config)).await?)
        }
        "hook_selftest" => {
            let a = args!(p, { node: String, repo: String });
            let env = env_for(ctx, &a.node).await?;
            out(blocking(move || hooks::selftest(&env, &a.repo)).await?)
        }
        "hook_fix_permissions" => {
            let a = args!(p, { node: String, repo: String });
            let env = env_for(ctx, &a.node).await?;
            out(blocking(move || {
                hooks::fix_permissions(&env, &a.repo)?;
                hooks::status(&env, &a.repo)
            })
            .await?)
        }
        "hook_uninstall" => {
            let a = args!(p, { node: String, repo: String });
            let env = env_for(ctx, &a.node).await?;
            out(blocking(move || hooks::uninstall(&env, &a.repo)).await?)
        }
        "hook_files" => {
            let a = args!(p, { node: String, repo: String });
            let env = env_for(ctx, &a.node).await?;
            out(blocking(move || hook_files::list(&env, &a.repo)).await?)
        }
        "hook_file_read" => {
            let a = args!(p, { node: String, repo: String, name: String });
            let env = env_for(ctx, &a.node).await?;
            out(blocking(move || hook_files::read(&env, &a.repo, &a.name)).await?)
        }
        "hook_file_check" => {
            let a = args!(p, { node: String, repo: String, name: String, content: String });
            let env = env_for(ctx, &a.node).await?;
            out(blocking(move || hook_files::check(&env, &a.repo, &a.name, &a.content)).await?)
        }
        "hook_file_preview" => {
            let a = args!(p, { node: String, repo: String, name: String, content: String });
            let env = env_for(ctx, &a.node).await?;
            out(blocking(move || hook_files::preview(&env, &a.repo, &a.name, &a.content)).await?)
        }
        "hook_file_save" => {
            let a = args!(p, { node: String, repo: String, name: String, content: String, base_sha256: Option<String>, allow_errors: Option<bool> });
            let env = env_for(ctx, &a.node).await?;
            out(blocking(move || {
                hook_files::save(&env, &a.repo, &a.name, &a.content, a.base_sha256.as_deref(), a.allow_errors.unwrap_or(false))
            }).await?)
        }
        "hook_file_backups" => {
            let a = args!(p, { node: String, repo: String, name: String });
            let env = env_for(ctx, &a.node).await?;
            out(blocking(move || hook_files::backups(&env, &a.repo, &a.name)).await?)
        }
        "hook_file_restore" => {
            let a = args!(p, { node: String, repo: String, name: String, id: String });
            let env = env_for(ctx, &a.node).await?;
            out(blocking(move || hook_files::restore(&env, &a.repo, &a.name, &a.id)).await?)
        }
        "hook_file_delete" => {
            let a = args!(p, { node: String, repo: String, name: String });
            let env = env_for(ctx, &a.node).await?;
            out(blocking(move || hook_files::delete(&env, &a.repo, &a.name)).await?)
        }
        "hook_default_script" => {
            let a = args!(p, { node: String, hook: String });
            let env = env_for(ctx, &a.node).await?;
            out(super::hook_defaults::script(env.node.platform(), &a.hook))
        }
        "hook_use_defaults" => {
            let a = args!(p, { node: String, repo: String });
            let env = env_for(ctx, &a.node).await?;
            out(blocking(move || hook_files::use_defaults(&env, &a.repo)).await?)
        }
        "server_hook_locate" => {
            let a = args!(p, { url: String, script: String });
            let env = env_for(ctx, "local").await?;
            out(blocking(move || Ok(super::locate::hook_repo(&env, &a.url, &a.script))).await?)
        }
        "hook_enable" => {
            let a = args!(p, { node: String, repo: String, name: String });
            let env = env_for(ctx, &a.node).await?;
            out(blocking(move || hook_files::enable(&env, &a.repo, &a.name)).await?)
        }
        "hook_disable" => {
            let a = args!(p, { node: String, repo: String, name: String });
            let env = env_for(ctx, &a.node).await?;
            out(blocking(move || hook_files::disable(&env, &a.repo, &a.name)).await?)
        }
        "hook_rules_get" => {
            let a = args!(p, { node: String, repo: String });
            let env = env_for(ctx, &a.node).await?;
            out(blocking(move || hook_rules::status(&env, &a.repo)).await?)
        }
        "hook_rules_preview" => {
            let a = args!(p, { node: String, repo: String, config: hook_rules::RulesConfig });
            let env = env_for(ctx, &a.node).await?;
            out(blocking(move || hook_rules::preview(&env, &a.repo, &a.config)).await?)
        }
        "hook_rules_save" => {
            let a = args!(p, { node: String, repo: String, config: hook_rules::RulesConfig, confirm_overwrite: Option<bool> });
            let env = env_for(ctx, &a.node).await?;
            out(blocking(move || hook_rules::save(&env, &a.repo, &a.config, a.confirm_overwrite.unwrap_or(false))).await?)
        }
        "hook_rules_remove" => {
            let a = args!(p, { node: String, repo: String, confirm_overwrite: Option<bool> });
            let env = env_for(ctx, &a.node).await?;
            out(blocking(move || hook_rules::remove(&env, &a.repo, a.confirm_overwrite.unwrap_or(false))).await?)
        }
        "hook_message_get" => {
            let a = args!(p, { node: String, repo: String });
            let env = env_for(ctx, &a.node).await?;
            out(blocking(move || hook_message::status(&env, &a.repo)).await?)
        }
        "hook_message_preview" => {
            let a = args!(p, { node: String, repo: String, config: hook_message::MessageConfig });
            let env = env_for(ctx, &a.node).await?;
            out(blocking(move || hook_message::preview(&env, &a.repo, &a.config)).await?)
        }
        "hook_message_save" => {
            let a = args!(p, { node: String, repo: String, config: hook_message::MessageConfig, confirm_overwrite: Option<bool> });
            let env = env_for(ctx, &a.node).await?;
            out(blocking(move || hook_message::save(&env, &a.repo, &a.config, a.confirm_overwrite.unwrap_or(false))).await?)
        }
        "hook_message_remove" => {
            let a = args!(p, { node: String, repo: String, confirm_overwrite: Option<bool> });
            let env = env_for(ctx, &a.node).await?;
            out(blocking(move || hook_message::remove(&env, &a.repo, a.confirm_overwrite.unwrap_or(false))).await?)
        }

        "backup_list" => {
            let a = args!(p, { node: String, repo: Option<String> });
            let env = env_for(ctx, &a.node).await?;
            out(blocking(move || backup::list(&env, a.repo.as_deref())).await?)
        }
        "backup_create" => {
            let a = args!(p, { node: String, repo: String });
            let env = env_for(ctx, &a.node).await?;
            let ctx = ctx.clone();
            out(blocking(move || {
                backup::create(&env, &a.repo, "manual", &|progress| {
                    let _ = ctx.emit("svn-progress", progress);
                })
            })
            .await?)
        }
        "backup_delete" => {
            let a = args!(p, { node: String, repo: String, id: String });
            let env = env_for(ctx, &a.node).await?;
            out(blocking(move || backup::delete(&env, &a.repo, &a.id)).await?)
        }
        "backup_restore" => {
            let a = args!(p, { node: String, repo: String, id: String, confirm: String });
            let env = env_for(ctx, &a.node).await?;
            let ctx = ctx.clone();
            out(blocking(move || {
                backup::restore(&env, &svnserve::GLOBAL, &a.repo, &a.id, &a.confirm, &|progress| {
                    let _ = ctx.emit("svn-progress", progress);
                })
            })
            .await?)
        }
        "server_schedule_get" => {
            let a = args!(p, { node: String });
            let env = env_for(ctx, &a.node).await?;
            out(blocking(move || cron::get(remote_only(&env)?, cron::CRONTAB)).await?)
        }
        "server_schedule_preview" => {
            let a = args!(p, { node: String, time: String, weekdays: Option<Vec<u8>>, keep: Option<u32> });
            let env = env_for(ctx, &a.node).await?;
            let plan = cron::Plan { time: a.time, weekdays: a.weekdays.unwrap_or_default(), keep: a.keep.unwrap_or(7) };
            out(blocking(move || cron::preview(remote_only(&env)?, cron::CRONTAB, &plan)).await?)
        }
        "server_schedule_save" => {
            let a = args!(p, { node: String, time: String, weekdays: Option<Vec<u8>>, keep: Option<u32> });
            let env = env_for(ctx, &a.node).await?;
            let plan = cron::Plan { time: a.time, weekdays: a.weekdays.unwrap_or_default(), keep: a.keep.unwrap_or(7) };
            out(blocking(move || cron::save(remote_only(&env)?, cron::CRONTAB, &plan)).await?)
        }
        "server_schedule_remove" => {
            let a = args!(p, { node: String });
            let env = env_for(ctx, &a.node).await?;
            out(blocking(move || cron::remove(remote_only(&env)?, cron::CRONTAB)).await?)
        }
        "server_schedule_run" => {
            let a = args!(p, { node: String });
            let env = env_for(ctx, &a.node).await?;
            let ctx = ctx.clone();
            out(blocking(move || {
                cron::run_now(remote_only(&env)?, cron::CRONTAB, &mut |progress| {
                    let _ = ctx.emit("schedule-progress", progress);
                })
            })
            .await?)
        }
        "server_schedule_cancel" => {
            let a = args!(p, { node: String });
            out(json!({ "cancelled": cron::cancel(&a.node) }))
        }
        "server_schedule_log" => {
            let a = args!(p, { node: String });
            let env = env_for(ctx, &a.node).await?;
            out(blocking(move || cron::log(remote_only(&env)?, cron::CRONTAB)).await?)
        }

        "repo_dump" => {
            #[derive(Deserialize)]
            struct Args {
                node: String,
                #[serde(flatten)]
                params: dump::DumpParams,
            }
            let a = decode::<Args>(p)?;
            let env = env_for(ctx, &a.node).await?;
            let ctx = ctx.clone();
            out(blocking(move || {
                dump::dump(&env, &a.params, &mut |progress| {
                    let _ = ctx.emit("dump-progress", progress);
                })
            })
            .await?)
        }
        "repo_load_check" => {
            let a = args!(p, { node: String, source: String, path: String });
            let env = env_for(ctx, &a.node).await?;
            out(blocking(move || dump::load_check(&env, &a.source, &a.path)).await?)
        }
        "repo_load" => {
            #[derive(Deserialize)]
            struct Args {
                node: String,
                #[serde(flatten)]
                params: dump::LoadParams,
            }
            let a = decode::<Args>(p)?;
            let env = env_for(ctx, &a.node).await?;
            let ctx = ctx.clone();
            out(blocking(move || {
                dump::load(&env, &a.params, &mut |progress| {
                    let _ = ctx.emit("dump-progress", progress);
                })
            })
            .await?)
        }
        "dump_status" => {
            let a = args!(p, { node: String });
            out(json!({ "jobs": dump::status(&a.node) }))
        }
        "dump_cancel" => {
            let a = args!(p, { node: String, repo: String });
            out(json!({ "cancelled": dump::cancel(&a.node, &a.repo) }))
        }
        _ => Err(unknown()),
    }
}

/// The schedule that lives on the server exists for SSH nodes only.
fn remote_only(env: &Env) -> Result<&Env, CommandError> {
    if env.node.is_local() {
        return Err(CommandError::other(tr!("装到服务器上的定时备份只用于 SSH 远程节点；这台电脑的定时备份由打开着的 OpenSvn 执行。")));
    }
    Ok(env)
}

#[derive(Serialize)]
struct ScheduledEvent {
    node: String,
    repo: String,
    ok: bool,
    id: Option<String>,
    error: Option<String>,
}

static LAST_REMOTE_TRY: std::sync::Mutex<Option<std::collections::HashMap<String, std::time::Instant>>> =
    std::sync::Mutex::new(None);

/// A remote node that could not be reached is tried again after a while, not every 30 seconds.
fn remote_retry_due(id: &str) -> bool {
    let mut guard = LAST_REMOTE_TRY.lock().unwrap_or_else(|e| e.into_inner());
    let map = guard.get_or_insert_with(Default::default);
    match map.get(id) {
        Some(t) if t.elapsed() < std::time::Duration::from_secs(300) => false,
        _ => {
            map.insert(id.to_string(), std::time::Instant::now());
            true
        }
    }
}

/// One look at the schedule: runs the daily backups of every node that is due (a remote node
/// only when the app is open and the server answers).
pub fn scheduled_tick(ctx: &Ctx) {
    for cfg in config::load(&ctx.config_dir) {
        if !backup::is_due(&cfg, timeutil::unix_now()) {
            continue;
        }
        let env = if cfg.is_ssh() {
            if !remote_retry_due(&cfg.id) {
                continue;
            }
            match build_env(&ctx.config_dir, &cfg.id) {
                Ok(env) => env,
                Err(_) => continue,
            }
        } else {
            Env::local(cfg)
        };
        // A schedule installed on the server replaces this one, whichever computer installed it.
        if !env.node.is_local() && !cron::app_may_run(&env, cron::CRONTAB) {
            continue;
        }
        if tools::find(env.node.as_ref(), "svnadmin", false).is_none() {
            continue;
        }
        let results = backup::run_due(&ctx.config_dir, &env, timeutil::unix_now(), &|progress| {
            let _ = ctx.emit("svn-progress", progress);
        });
        for r in results {
            let _ = ctx.emit("server-backup", ScheduledEvent { node: env.cfg.id.clone(), repo: r.repo, ok: r.ok, id: r.id, error: r.error });
        }
    }
}
