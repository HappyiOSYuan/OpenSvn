// RPC commands of the access and history features: argument checks and forwarding.
// Routed here from `rpc.rs` (`dispatch`).

use std::time::Instant;

use serde::{Deserialize, Serialize};
use serde_json::Value;

use super::bugtraq::{self, BugtraqMatch, BugtraqRule, ManualRule, RulesResult};
use super::clientcert::{self, CertDetails, ClientCertEntry};
use super::history::{self, CacheStatus, Fields, Hit, Range, RepoRef, SearchSpec, SyncMode};
use super::sshconn::{self, SshProgram, SshTestResult, SshTools, TrustResult};
use super::wcformat::{self, UpgradeResult, WcFormat};
use crate::commands::{validate_wc_path, SvnProgress};
use crate::rpc::Ctx;
use crate::svn::error::{CommandError, ErrorKind};
use crate::svn::executor::register_cancel;
use crate::svn::net::{Credentials, NetCall};
use crate::svn::store;
use crate::svn::operations;

fn decode<T: serde::de::DeserializeOwned>(params: Value) -> Result<T, CommandError> {
    let params = if params.is_null() { serde_json::json!({}) } else { params };
    serde_json::from_value(params).map_err(|e| CommandError::other(tr!("参数无效：{e}", e)))
}

fn encode<T: Serialize>(result: Result<T, CommandError>) -> Result<Value, CommandError> {
    result.and_then(|v| serde_json::to_value(v).map_err(|e| CommandError::other(e.to_string())))
}

/// Route a method of this group; None when it is not one of ours.
pub async fn dispatch(ctx: &Ctx, method: &str, p: Value) -> Option<Result<Value, CommandError>> {
    macro_rules! args {
        ({ $($field:ident : $ty:ty),* $(,)? }) => {{
            #[derive(Deserialize)]
            #[serde(rename_all = "camelCase")]
            struct Args { $($field: $ty),* }
            match decode::<Args>(p) {
                Ok(a) => a,
                Err(e) => return Some(Err(e)),
            }
        }};
    }
    Some(match method {
        "wc_format_check" => {
            let a = args!({ path: String });
            encode(wc_format_check(a.path))
        }
        "svn_upgrade" => {
            let a = args!({ path: String });
            encode(svn_upgrade(ctx, a.path).await)
        }
        "client_cert_list" => encode(Ok(client_cert_list(ctx))),
        "client_cert_set" => {
            let a = args!({ server: String, file: String, passphrase: Option<String>, remember: Option<bool> });
            encode(client_cert_set(ctx, a.server, a.file, a.passphrase.unwrap_or_default(), a.remember.unwrap_or(true)))
        }
        "client_cert_remove" => {
            let a = args!({ server: String });
            encode(clientcert::remove(&ctx.config_dir, &a.server))
        }
        "client_cert_inspect" => {
            let a = args!({ file: String, passphrase: Option<String> });
            encode(client_cert_inspect(a.file, a.passphrase.unwrap_or_default()))
        }
        "client_cert_unlock" => {
            let a = args!({ server: String, passphrase: String });
            encode(clientcert::unlock(&ctx.config_dir, &a.server, &a.passphrase))
        }
        "client_cert_reminders" => encode(clientcert::due_reminders(&ctx.config_dir)),
        "ssh_test" => {
            let a = args!({ url: String });
            encode(ssh_test(ctx, a.url).await)
        }
        "ssh_trust_host" => {
            let a = args!({ host: String, fingerprint: String, port: Option<u16> });
            encode(ssh_trust_host(a.host, a.fingerprint, a.port).await)
        }
        "ssh_info" => encode(Ok(ssh_info(ctx).await)),
        "history_cache_status" => {
            let a = args!({ path: String });
            encode(history_cache_status(ctx, a.path).await)
        }
        "history_cache_list" => encode(Ok(history_cache_list(ctx))),
        "history_cache_build" | "history_cache_update" => {
            let a = args!({ path: String, credentials: Option<Credentials> });
            encode(history_cache_fill(ctx, a.path, a.credentials, SyncMode::Fill).await)
        }
        "history_cache_rebuild" => {
            let a = args!({ path: String, credentials: Option<Credentials> });
            encode(history_cache_fill(ctx, a.path, a.credentials, SyncMode::Rebuild).await)
        }
        "history_cache_clear" => {
            let a = args!({ path: Option<String>, uuid: Option<String> });
            encode(history_cache_clear(ctx, a.path, a.uuid).await)
        }
        "history_search" => {
            let a = args!({
                path: String,
                query: String,
                fields: Option<Vec<String>>,
                range: Option<Range>,
                limit: Option<u32>,
                offset: Option<u32>,
                scope: Option<String>,
                search_id: Option<String>,
                credentials: Option<Credentials>
            });
            encode(
                history_search(
                    ctx,
                    SearchRequest {
                        path: a.path,
                        query: a.query,
                        fields: a.fields.unwrap_or_default(),
                        range: a.range.unwrap_or_default(),
                        limit: a.limit.unwrap_or(50),
                        offset: a.offset.unwrap_or(0),
                        scope: a.scope,
                        search_id: a.search_id,
                        credentials: a.credentials,
                    },
                )
                .await,
            )
        }
        "bugtraq_rules" => {
            let a = args!({ path: String });
            encode(bugtraq_rules(ctx, a.path).await)
        }
        "bugtraq_manual_set" => {
            let a = args!({ path: String, rule: ManualRule });
            encode(bugtraq_manual_set(ctx, a.path, a.rule))
        }
        "bugtraq_manual_remove" => {
            let a = args!({ path: String });
            encode(bugtraq_manual_remove(ctx, a.path))
        }
        "bugtraq_match" => {
            let a = args!({ text: String, rules: BugtraqRule });
            encode(bugtraq::find_matches(&a.text, &a.rules))
        }
        "bugtraq_validate" => {
            let a = args!({ rules: Option<BugtraqRule>, manual: Option<ManualRule> });
            encode(bugtraq_validate(a.rules, a.manual))
        }
        _ => return None,
    })
}

// ---- A: working copy format ---------------------------------------------------------------------

pub fn wc_format_check(path: String) -> Result<WcFormat, CommandError> {
    validate_wc_path(&path)?;
    wcformat::check(&path)
}

/// `svn upgrade`, with an `svn-progress` event `{ op: "upgrade", line, files_done }` per line.
pub async fn svn_upgrade(ctx: &Ctx, path: String) -> Result<UpgradeResult, CommandError> {
    validate_wc_path(&path)?;
    let result = wcformat::upgrade(&path, |line, count| {
        let _ = ctx.emit("svn-progress", SvnProgress { op: "upgrade", line: line.to_string(), files_done: count, phase: None, files_total: None });
    })
    .await?;
    // What was cached about the old working copy is of no use any more.
    crate::status_cache::remove(&ctx.config_dir, &path);
    Ok(result)
}

// ---- B: client certificates ------------------------------------------------------------------------

pub fn client_cert_list(ctx: &Ctx) -> Vec<ClientCertEntry> {
    clientcert::list(&ctx.config_dir)
}

pub fn client_cert_set(ctx: &Ctx, server: String, file: String, passphrase: String, remember: bool) -> Result<ClientCertEntry, CommandError> {
    clientcert::set(&ctx.config_dir, &server, &file, &passphrase, remember)
}

pub fn client_cert_inspect(file: String, passphrase: String) -> Result<CertDetails, CommandError> {
    clientcert::inspect(&file, &passphrase)
}

// ---- C: svn+ssh ---------------------------------------------------------------------------------------

fn ssh_program(ctx: &Ctx) -> SshProgram {
    store::load_settings(&ctx.config_dir).ssh_program
}

pub async fn ssh_test(ctx: &Ctx, url: String) -> Result<SshTestResult, CommandError> {
    sshconn::test(&url, &ssh_program(ctx), &SshTools::system()).await
}

pub async fn ssh_trust_host(host: String, fingerprint: String, port: Option<u16>) -> Result<TrustResult, CommandError> {
    sshconn::trust_host(&SshTools::system(), &host, port, &fingerprint).await
}

#[derive(Debug, Clone, Serialize)]
pub struct SshInfo {
    pub program: SshProgram,
    /// The program that will run (`ssh`, or the chosen path).
    pub executable: String,
    /// Whether it was found.
    pub found: bool,
    pub keys: Vec<KeyInfo>,
    pub agent_has_keys: bool,
    pub known_hosts: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct KeyInfo {
    pub path: String,
    pub encrypted: bool,
}

pub async fn ssh_info(ctx: &Ctx) -> SshInfo {
    let program = ssh_program(ctx);
    let tools = SshTools::system();
    let (executable, _) = sshconn::program_command(&program);
    let found = std::path::Path::new(&executable).is_file() || which(&executable);
    SshInfo {
        program,
        executable,
        found,
        keys: sshconn::find_keys(&tools.home).into_iter().map(|k| KeyInfo { path: k.path, encrypted: k.encrypted }).collect(),
        agent_has_keys: sshconn::agent_has_keys(&tools).await,
        known_hosts: tools.known_hosts().to_string_lossy().into_owned(),
    }
}

/// Is `name` a program on the path?
fn which(name: &str) -> bool {
    let Some(paths) = std::env::var_os("PATH") else { return false };
    std::env::split_paths(&paths).any(|dir| {
        let plain = dir.join(name);
        plain.is_file() || (cfg!(windows) && dir.join(format!("{name}.exe")).is_file())
    })
}

// ---- D: history cache and search --------------------------------------------------------------------------

async fn repo_ref(path: &str) -> Result<RepoRef, CommandError> {
    validate_wc_path(path)?;
    let info = operations::info(path).await?;
    Ok(RepoRef { uuid: info.uuid, root: info.repository_root, url: info.url })
}

pub async fn history_cache_status(ctx: &Ctx, path: String) -> Result<CacheStatus, CommandError> {
    let repo = repo_ref(&path).await?;
    let file = history::cache_file(&ctx.config_dir, &repo.uuid)?;
    let mut status = history::status_of_file(&file, &repo.uuid);
    if status.root.is_empty() {
        status.root = repo.root;
    }
    Ok(status)
}

pub fn history_cache_list(ctx: &Ctx) -> Vec<CacheStatus> {
    history::list_all(&ctx.config_dir)
}

pub async fn history_cache_clear(ctx: &Ctx, path: Option<String>, uuid: Option<String>) -> Result<u32, CommandError> {
    let uuid = match (uuid, path) {
        (Some(u), _) => Some(u),
        (None, Some(p)) => Some(repo_ref(&p).await?.uuid),
        (None, None) => None,
    };
    history::clear(&ctx.config_dir, uuid.as_deref())
}

/// Fill the cache (first fill, resume, update) or, in `Rebuild` mode, delete it and fill it again.
/// Emits `history-cache-progress` `{ path, uuid, done, total }` after every batch;
/// `svn_cancel("history_cache")` stops it after the batch that is running, and what was stored stays.
pub async fn history_cache_fill(ctx: &Ctx, path: String, credentials: Option<Credentials>, mode: SyncMode) -> Result<CacheStatus, CommandError> {
    let repo = repo_ref(&path).await?;
    let call = NetCall::for_url(Some(&ctx.config_dir), &repo.root, credentials.as_ref()).await;
    let head = match operations::head_revision(&path, &call.session).await {
        Ok(h) => h,
        Err(e) => return Err(call.finish::<u64>(Err(e)).await.unwrap_err()),
    };
    let cancel = history::cancel_handle();
    let result = history::sync(&ctx.config_dir, &repo, head, &call.session, history::SyncOptions::new(mode), &cancel, |p| {
        let _ = ctx.emit("history-cache-progress", serde_json::json!({ "path": path, "uuid": p.uuid, "done": p.done, "total": p.total }));
    })
    .await;
    call.finish(result).await
}

pub struct SearchRequest {
    pub path: String,
    pub query: String,
    pub fields: Vec<String>,
    pub range: Range,
    pub limit: u32,
    pub offset: u32,
    pub scope: Option<String>,
    pub search_id: Option<String>,
    pub credentials: Option<Credentials>,
}

#[derive(Debug, Clone, Serialize)]
pub struct HistorySearchResult {
    /// `cache` or `server`.
    pub source: &'static str,
    pub hits: Vec<Hit>,
    /// Matches in the range (the cache knows; a server search only has `found`).
    pub total: Option<u64>,
    /// Matches older or newer than the range (cache only).
    pub outside_range: Option<u64>,
    /// Every revision was looked at (a server search stops once the page is full).
    pub complete: bool,
    /// Server search: the revision it had reached.
    pub scanned_rev: Option<u64>,
    pub scanned: u64,
    pub found: u64,
    pub elapsed_ms: u64,
    pub cache: CacheStatus,
    /// The query is a revision number (`4790`, `r4790`).
    pub revision_query: Option<u64>,
}

/// Search the history: in the cache when there is a complete one, on the server otherwise. The
/// server search streams `history-search-batch` `{ search_id, hits, scanned_rev, scanned }` events
/// and `svn_cancel("history_search")` stops it.
pub async fn history_search(ctx: &Ctx, req: SearchRequest) -> Result<HistorySearchResult, CommandError> {
    let started = Instant::now();
    let query = history::check_query(&req.query)?;
    let fields = Fields::parse(&req.fields)?;
    let repo = repo_ref(&req.path).await?;
    let whole_repo = req.scope.as_deref() == Some("repo");
    if let Some(s) = req.scope.as_deref() {
        if s != "repo" && s != "path" {
            return Err(CommandError::with_kind(ErrorKind::InvalidValue, tr!("scope 只能是 path 或 repo")));
        }
    }
    let spec = SearchSpec {
        query: query.clone(),
        fields,
        range: req.range.clone(),
        limit: req.limit.clamp(1, 500) as usize,
        offset: req.offset as usize,
        scope: (!whole_repo).then(|| repo.path_in_repo()),
    };
    let file = history::cache_file(&ctx.config_dir, &repo.uuid)?;
    let cache = history::status_of_file(&file, &repo.uuid);
    let revision_query = history::revision_query(&query);
    if cache.state == "complete" {
        let dir = ctx.config_dir.clone();
        let uuid = repo.uuid.clone();
        let found = tokio::task::spawn_blocking(move || history::search_cache(&dir, &uuid, &spec)).await.map_err(|e| CommandError::other(e.to_string()))??;
        return Ok(HistorySearchResult {
            source: "cache",
            total: Some(found.total),
            outside_range: Some(found.outside_range),
            complete: true,
            scanned_rev: Some(cache.last_rev),
            scanned: cache.revision_count,
            found: found.total,
            hits: found.hits,
            elapsed_ms: history::millis_since(started),
            cache,
            revision_query,
        });
    }
    let url = if whole_repo { repo.root.clone() } else { repo.url.clone() };
    let call = NetCall::for_url(Some(&ctx.config_dir), &url, req.credentials.as_ref()).await;
    let cancel = register_cancel("history_search");
    let id = req.search_id.clone();
    let outcome = history::search_server(&call.session, &url, &spec, &cancel, |batch| {
        let _ = ctx.emit("history-search-batch", serde_json::json!({ "search_id": id, "hits": batch.hits, "scanned_rev": batch.scanned_rev, "scanned": batch.scanned }));
    })
    .await;
    let found = call.finish(outcome).await?;
    Ok(HistorySearchResult {
        source: "server",
        total: None,
        outside_range: None,
        complete: found.complete,
        scanned_rev: Some(found.scanned_rev),
        scanned: found.scanned,
        found: found.found,
        hits: found.hits,
        elapsed_ms: history::millis_since(started),
        cache,
        revision_query,
    })
}

// ---- E: issue tracker links -------------------------------------------------------------------------------------

fn manual_key(path: &str) -> String {
    wcformat::wc_root_of(std::path::Path::new(path)).map(|r| r.to_string_lossy().into_owned()).unwrap_or_else(|| path.to_string())
}

pub async fn bugtraq_rules(ctx: &Ctx, path: String) -> Result<RulesResult, CommandError> {
    validate_wc_path(&path)?;
    let repo = bugtraq::read_repo_rule(&path).await?;
    let manual = store::load_settings(&ctx.config_dir).bugtraq_manual.get(&manual_key(&path)).cloned();
    Ok(bugtraq::resolve(repo, manual))
}

pub fn bugtraq_manual_set(ctx: &Ctx, path: String, rule: ManualRule) -> Result<RulesResult, CommandError> {
    validate_wc_path(&path)?;
    bugtraq::manual_to_rule(&rule)?;
    let mut settings = store::load_settings(&ctx.config_dir);
    settings.bugtraq_manual.insert(manual_key(&path), rule.clone());
    store::save_settings(&ctx.config_dir, &settings)?;
    Ok(bugtraq::resolve(None, Some(rule)))
}

pub fn bugtraq_manual_remove(ctx: &Ctx, path: String) -> Result<(), CommandError> {
    let mut settings = store::load_settings(&ctx.config_dir);
    if settings.bugtraq_manual.remove(&manual_key(&path)).is_some() {
        store::save_settings(&ctx.config_dir, &settings)?;
    }
    Ok(())
}

/// Check a rule (or a manual one) without saving it: `invalid_value` says what is wrong.
pub fn bugtraq_validate(rules: Option<BugtraqRule>, manual: Option<ManualRule>) -> Result<BugtraqRule, CommandError> {
    let rule = match (rules, manual) {
        (Some(r), _) => r,
        (None, Some(m)) => bugtraq::manual_to_rule(&m)?,
        (None, None) => return Err(CommandError::with_kind(ErrorKind::InvalidValue, tr!("没有给出规则"))),
    };
    bugtraq::validate(&rule)?;
    Ok(rule)
}

#[allow(dead_code)]
fn _types(_: &[BugtraqMatch]) {}
