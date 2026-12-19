// OpenSvn original code. The rpc methods of server management. Parameters are camelCase like
// every other method; `node` is the node id (only `local` until the SSH batch).

use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

use super::authz::{self, ProtectParams, RuleEdit, SaveOptions};
use super::config::{self, NodePatch};
use super::env::Env;
use super::{autorun, backup, hooks, repos, svnserve, timeutil, tools, users};
use crate::rpc::Ctx;
use crate::svn::error::CommandError;

fn decode<T: DeserializeOwned>(params: Value) -> Result<T, CommandError> {
    let params = if params.is_null() { json!({}) } else { params };
    serde_json::from_value(params).map_err(|e| CommandError::other(format!("参数无效：{e}")))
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
        .map_err(|e| CommandError::other(format!("后台任务失败：{e}")))?
}

pub fn env_for(ctx: &Ctx, node: &str) -> Result<Env, CommandError> {
    Ok(Env::local(config::get(&ctx.config_dir, node)?))
}

#[derive(Serialize)]
struct ProtectPreview {
    text: String,
    preview: authz::Preview,
    side_effects: Vec<&'static str>,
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
    let known = ["server_", "repo_admin_", "users_", "authz_", "hook_", "backup_"];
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
            let a = args!(p, { node: String, patch: NodePatch });
            let dir = ctx.config_dir.clone();
            out(blocking(move || config::set(&dir, &a.node, &a.patch)).await?)
        }
        "server_tools" => {
            let a = args!(p, { refresh: Option<bool> });
            let dir = ctx.config_dir.clone();
            out(blocking(move || {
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
            let env = env_for(ctx, &a.node)?;
            out(blocking(move || Ok(svnserve::GLOBAL.status(&env))).await?)
        }
        "server_start" => {
            let a = args!(p, { node: String });
            let env = env_for(ctx, &a.node)?;
            out(blocking(move || svnserve::GLOBAL.start(&env)).await?)
        }
        "server_stop" => {
            let a = args!(p, { node: String });
            let env = env_for(ctx, &a.node)?;
            out(blocking(move || svnserve::GLOBAL.stop(&env)).await?)
        }
        "server_autostart" => {
            let a = args!(p, { node: String });
            let env = env_for(ctx, &a.node)?;
            out(blocking(move || {
                let svnserve = tools::require(env.node.as_ref(), "svnserve")?;
                Ok(autorun::autostart_here(&svnserve.path, &env.cfg.root, env.cfg.port, env.cfg.listen_host()))
            })
            .await?)
        }
        "server_firewall" => {
            let a = args!(p, { node: String });
            let env = env_for(ctx, &a.node)?;
            out(blocking(move || {
                let svnserve = tools::find(env.node.as_ref(), "svnserve", false).map(|t| t.path).unwrap_or_default();
                Ok(autorun::firewall(autorun::current_platform(), &svnserve, env.cfg.port))
            })
            .await?)
        }

        "repo_admin_list" => {
            let a = args!(p, { node: String });
            let env = env_for(ctx, &a.node)?;
            out(blocking(move || repos::list(&env)).await?)
        }
        "repo_admin_info" => {
            let a = args!(p, { node: String, name: String });
            let env = env_for(ctx, &a.node)?;
            out(blocking(move || repos::info(&env, &a.name)).await?)
        }
        "repo_admin_tree" => {
            let a = args!(p, { node: String, repo: String, path: Option<String> });
            let env = env_for(ctx, &a.node)?;
            out(blocking(move || repos::tree(&env, &a.repo, a.path.as_deref().unwrap_or("/"))).await?)
        }
        "repo_admin_create" => {
            let a = args!(p, { node: String, name: String, standard_layout: Option<bool> });
            let env = env_for(ctx, &a.node)?;
            out(blocking(move || repos::create(&env, &a.name, a.standard_layout.unwrap_or(false))).await?)
        }
        "repo_admin_delete" => {
            let a = args!(p, { node: String, name: String, confirm: String });
            let env = env_for(ctx, &a.node)?;
            out(blocking(move || repos::delete(&env, &a.name, &a.confirm)).await?)
        }
        "repo_admin_url" => {
            let a = args!(p, { node: String, name: String });
            let env = env_for(ctx, &a.node)?;
            out(blocking(move || {
                repos::require_repo(&env, &a.name)?;
                let status = svnserve::GLOBAL.status(&env);
                let (local, lan) = svnserve::repo_urls(&status, &a.name);
                Ok(Urls { local, lan })
            })
            .await?)
        }

        "users_list" => {
            let a = args!(p, { node: String });
            let env = env_for(ctx, &a.node)?;
            out(blocking(move || users::overview(&env)).await?)
        }
        "users_add" => {
            let a = args!(p, { node: String, name: String, password: Option<String> });
            let env = env_for(ctx, &a.node)?;
            out(blocking(move || users::add_user(&env, &a.name, a.password.as_deref())).await?)
        }
        "users_reset_password" => {
            let a = args!(p, { node: String, name: String, password: Option<String> });
            let env = env_for(ctx, &a.node)?;
            out(blocking(move || users::reset_password(&env, &a.name, a.password.as_deref())).await?)
        }
        "users_remove" => {
            let a = args!(p, { node: String, name: String });
            let env = env_for(ctx, &a.node)?;
            out(blocking(move || users::remove_user(&env, &a.name)).await?)
        }
        "users_group_add" => {
            let a = args!(p, { node: String, name: String });
            let env = env_for(ctx, &a.node)?;
            out(blocking(move || users::add_group(&env, &a.name)).await?)
        }
        "users_group_remove" => {
            let a = args!(p, { node: String, name: String });
            let env = env_for(ctx, &a.node)?;
            out(blocking(move || users::remove_group(&env, &a.name)).await?)
        }
        "users_group_set_members" => {
            let a = args!(p, { node: String, name: String, members: Vec<String> });
            let env = env_for(ctx, &a.node)?;
            out(blocking(move || users::set_members(&env, &a.name, &a.members)).await?)
        }

        "authz_get" => {
            let a = args!(p, { node: String });
            let env = env_for(ctx, &a.node)?;
            out(blocking(move || authz::get(&env)).await?)
        }
        "authz_parse" => {
            let a = args!(p, { text: String });
            out(authz::parse(&a.text))
        }
        "authz_preview" => {
            let a = args!(p, { node: String, text: String, base_sha256: Option<String> });
            let env = env_for(ctx, &a.node)?;
            out(blocking(move || authz::preview(&env, &a.text, a.base_sha256.as_deref())).await?)
        }
        "authz_save" => {
            let a = args!(p, { node: String, text: String, base_sha256: Option<String> });
            let env = env_for(ctx, &a.node)?;
            out(blocking(move || {
                authz::save_text(&env, &a.text, SaveOptions { base_sha: a.base_sha256.as_deref(), check_lockout: true })
            })
            .await?)
        }
        "authz_backups" => {
            let a = args!(p, { node: String });
            let env = env_for(ctx, &a.node)?;
            out(blocking(move || authz::backups(&env)).await?)
        }
        "authz_backup_text" => {
            let a = args!(p, { node: String, id: String });
            let env = env_for(ctx, &a.node)?;
            out(blocking(move || authz::backup_text(&env, &a.id)).await?)
        }
        "authz_rollback" => {
            let a = args!(p, { node: String, id: String, base_sha256: Option<String> });
            let env = env_for(ctx, &a.node)?;
            out(blocking(move || authz::rollback(&env, &a.id, a.base_sha256.as_deref())).await?)
        }
        "authz_effective" => {
            let a = args!(p, { node: String, user: Option<String>, repo: Option<String>, path: String });
            let env = env_for(ctx, &a.node)?;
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
            let env = env_for(ctx, &a.node)?;
            out(blocking(move || {
                let base = match a.base_text {
                    Some(t) => t,
                    None => authz::read_current(&env)?.0,
                };
                authz::apply_edits(&base, &a.edits)
            })
            .await?)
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
            let env = env_for(ctx, &a.node)?;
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
                Ok(ProtectPreview { text, preview, side_effects: authz::PROTECT_SIDE_EFFECTS.to_vec() })
            })
            .await?)
        }

        "hook_status" => {
            let a = args!(p, { node: String, repo: String });
            let env = env_for(ctx, &a.node)?;
            out(blocking(move || hooks::status(&env, &a.repo)).await?)
        }
        "hook_preview" => {
            let a = args!(p, { node: String, repo: String, config: hooks::HookConfig });
            let env = env_for(ctx, &a.node)?;
            out(blocking(move || hooks::preview(&env, &a.repo, &a.config)).await?)
        }
        "hook_install" => {
            let a = args!(p, { node: String, repo: String, config: hooks::HookConfig });
            let env = env_for(ctx, &a.node)?;
            out(blocking(move || hooks::install(&env, &a.repo, &a.config)).await?)
        }
        "hook_selftest" => {
            let a = args!(p, { node: String, repo: String });
            let env = env_for(ctx, &a.node)?;
            out(blocking(move || hooks::selftest(&env, &a.repo)).await?)
        }
        "hook_fix_permissions" => {
            let a = args!(p, { node: String, repo: String });
            let env = env_for(ctx, &a.node)?;
            out(blocking(move || {
                hooks::fix_permissions(&env, &a.repo)?;
                hooks::status(&env, &a.repo)
            })
            .await?)
        }
        "hook_uninstall" => {
            let a = args!(p, { node: String, repo: String });
            let env = env_for(ctx, &a.node)?;
            out(blocking(move || hooks::uninstall(&env, &a.repo)).await?)
        }

        "backup_list" => {
            let a = args!(p, { node: String, repo: Option<String> });
            let env = env_for(ctx, &a.node)?;
            out(blocking(move || backup::list(&env, a.repo.as_deref())).await?)
        }
        "backup_create" => {
            let a = args!(p, { node: String, repo: String });
            let env = env_for(ctx, &a.node)?;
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
            let env = env_for(ctx, &a.node)?;
            out(blocking(move || backup::delete(&env, &a.repo, &a.id)).await?)
        }
        "backup_restore" => {
            let a = args!(p, { node: String, repo: String, id: String, confirm: String });
            let env = env_for(ctx, &a.node)?;
            let ctx = ctx.clone();
            out(blocking(move || {
                backup::restore(&env, &svnserve::GLOBAL, &a.repo, &a.id, &a.confirm, &|progress| {
                    let _ = ctx.emit("svn-progress", progress);
                })
            })
            .await?)
        }
        _ => Err(unknown()),
    }
}

#[derive(Serialize)]
struct ScheduledEvent {
    repo: String,
    ok: bool,
    id: Option<String>,
    error: Option<String>,
}

/// One look at the schedule: runs the daily backups when they are due.
pub fn scheduled_tick(ctx: &Ctx) {
    let Ok(cfg) = config::get(&ctx.config_dir, config::LOCAL_ID) else { return };
    if !backup::is_due(&cfg, timeutil::unix_now()) {
        return;
    }
    let env = Env::local(cfg);
    if tools::find(env.node.as_ref(), "svnadmin", false).is_none() {
        return;
    }
    let results = backup::run_due(&ctx.config_dir, &env, timeutil::unix_now(), &|progress| {
        let _ = ctx.emit("svn-progress", progress);
    });
    for r in results {
        let _ = ctx.emit("server-backup", ScheduledEvent { repo: r.repo, ok: r.ok, id: r.id, error: r.error });
    }
}
