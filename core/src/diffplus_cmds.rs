// Commands of the diff-plus features: revert one change, patches, external tools.
// Argument validation and forwarding; the work is in `svn::diffplus`, `svn::patch`,
// `snapshot::{hunk, patch_ops}` and `ext_tools`.

use std::path::Path;

use serde::{Deserialize, Serialize};

use crate::commands::{config_dir_opt, snapshot_env, validate_wc_path};
use crate::ext_tools::{self, Kind, Opened, Vars};
use crate::rpc::Ctx;
use crate::snapshot::hunk::{self, HunkReverted};
use crate::snapshot::patch_ops::{self, PatchApplied, PatchUndone, RejectsCleaned};
use crate::snapshot::{self, capture};
use crate::svn::conflict::ResolveResult;
use crate::svn::diffplus::ChangeGroup;
use crate::svn::error::CommandError;
use crate::svn::executor::{execute_svn, execute_svn_bytes};
use crate::svn::net::{Credentials, NetCall, NetSession};
use crate::svn::operations::{self, check_targets, normalize_diff_target};
use crate::svn::patch::{self, PatchCreated, PatchPreview, PatchSource};
use crate::svn::rev_ops::{compare_base, Side};
use crate::svn::store;
use crate::svn::SvnError;

// ---- revert one change ---------------------------------------------------------------------

/// A place of a diff (`DiffFile.changes`) plus the fingerprint the diff came with.
#[derive(Debug, Clone, Deserialize)]
pub struct HunkRef {
    #[serde(alias = "oldStart")]
    pub old_start: u32,
    #[serde(alias = "oldCount")]
    pub old_count: u32,
    #[serde(alias = "newStart")]
    pub new_start: u32,
    #[serde(alias = "newCount")]
    pub new_count: u32,
    pub fingerprint: String,
}

/// Revert one place of a modified text file (see `svn::diffplus`). The whole file is stored first
/// (kind `hunk`); `snapshot_restore` with the returned id brings it back. `stale_diff` when the file
/// changed after the diff was shown, `patch_failed` when svn cannot take the change out.
pub async fn svn_revert_hunk(ctx: &Ctx, path: String, target: String, hunk: HunkRef) -> Result<HunkReverted, CommandError> {
    validate_wc_path(&path)?;
    let group = ChangeGroup {
        old_start: hunk.old_start,
        old_count: hunk.old_count,
        new_start: hunk.new_start,
        new_count: hunk.new_count,
    };
    Ok(hunk::revert_hunk(&snapshot_env(ctx), &path, &target, group, &hunk.fingerprint).await?)
}

// ---- patches --------------------------------------------------------------------------------

/// Write local changes, a commit or a comparison as patch text. The text is returned, not saved
/// (the shell saves it through `dialog:save-text`).
pub async fn svn_patch_create(
    ctx: &Ctx,
    path: String,
    source: PatchSource,
    git: bool,
    credentials: Option<Credentials>,
) -> Result<PatchCreated, CommandError> {
    validate_wc_path(&path)?;
    if source.revision.is_none() && source.compare.is_none() {
        return Ok(patch::create(&path, &source, git, &NetSession::none()).await?);
    }
    let call = NetCall::for_wc(config_dir_opt(ctx).as_deref(), &path, credentials.as_ref()).await;
    call.finish(patch::create(&path, &source, git, &call.session).await).await
}

/// `svn patch --dry-run`: what applying the file would do. Nothing changes in the working copy.
pub async fn svn_patch_preview(path: String, patch_file: String, strip: Option<u32>, reverse: bool) -> Result<PatchPreview, CommandError> {
    validate_wc_path(&path)?;
    Ok(patch::preview(&path, &patch_file, strip, reverse).await?)
}

/// Apply a patch; the files it changes are stored first (kind `patch`).
pub async fn svn_patch_apply(
    ctx: &Ctx,
    path: String,
    patch_file: String,
    strip: Option<u32>,
    reverse: bool,
) -> Result<PatchApplied, CommandError> {
    validate_wc_path(&path)?;
    Ok(patch_ops::apply(&snapshot_env(ctx), &path, &patch_file, strip, reverse).await?)
}

/// Undo an applied patch: the files come back, what it created and its reject files go.
pub async fn svn_patch_undo(ctx: &Ctx, path: String, snapshot_id: String) -> Result<PatchUndone, CommandError> {
    validate_wc_path(&path)?;
    Ok(patch_ops::undo(&snapshot_env(ctx), &path, &snapshot_id).await?)
}

/// Move reject files (`*.svnpatch.rej`) to the system trash.
pub async fn svn_patch_clean_rejects(path: String, files: Vec<String>) -> Result<RejectsCleaned, CommandError> {
    validate_wc_path(&path)?;
    Ok(patch_ops::clean_rejects(&path, &files)?)
}

// ---- external tools ----------------------------------------------------------------------------

fn settings_of(ctx: &Ctx) -> ext_tools::ExtToolsSettings {
    store::load_settings(&ctx.config_dir).ext_tools
}

pub async fn ext_tools_detect() -> Result<ext_tools::ExtToolsReport, CommandError> {
    tokio::task::spawn_blocking(ext_tools::detect).await.map_err(|e| CommandError::other(e.to_string()))
}

/// Check a custom command (`kind` is `diff` or `merge`); an invalid one fails with `invalid_value`.
pub fn ext_tool_validate(command: String, kind: String) -> Result<(), CommandError> {
    let kind = match kind.as_str() {
        "diff" => Kind::Diff,
        "merge" => Kind::Merge,
        other => return Err(CommandError::other(tr!("kind 只能是 diff 或 merge：{other}", other))),
    };
    ext_tools::validate_custom(&command, kind)
}

/// The content of `target` at `revision` (a repository read), or None when it did not exist there.
async fn cat_at(wc: &str, net: &NetSession, url: &str, revision: u64) -> Result<Option<Vec<u8>>, SvnError> {
    let peg = format!("{url}@{revision}");
    let rev = revision.to_string();
    let args = net.build(&["cat", "-r", rev.as_str()], &[peg.as_str()]);
    let refs: Vec<&str> = args.iter().map(String::as_str).collect();
    let result = if net.stdin.is_none() {
        execute_svn_bytes(&refs, Some(wc)).await
    } else {
        net.run(&args, Some(wc)).await.map(String::into_bytes)
    };
    match result {
        Ok(bytes) => Ok(Some(bytes)),
        // The file was not there at that revision: the other side is shown against nothing.
        Err(SvnError::CommandFailed(text)) if text.contains("E160013") || text.contains("E170000") || text.contains("W160013") => Ok(None),
        Err(e) => Err(e),
    }
}

/// Open the difference of one file in the chosen external tool, without waiting for it. `rev`: that
/// commit (r-1 against r); `rev_a` / `rev_b`: a comparison (`rev_b` a revision or "WORKING");
/// neither: BASE against the working file. The left side is a read-only temp file; the right side
/// is the working file itself when it is the working copy.
#[allow(clippy::too_many_arguments)]
pub async fn ext_tool_diff(
    ctx: &Ctx,
    path: String,
    target: String,
    rev: Option<u64>,
    rev_a: Option<u64>,
    rev_b: Option<Side>,
    tool: Option<String>,
    credentials: Option<Credentials>,
) -> Result<Opened, CommandError> {
    validate_wc_path(&path)?;
    check_targets(std::slice::from_ref(&target))?;
    let dir = ext_tools::new_temp_dir()?;
    let working = Path::new(&path).join(&target);
    let name = target.rsplit('/').next().unwrap_or(&target).to_string();
    let call = NetCall::for_wc(config_dir_opt(ctx).as_deref(), &path, credentials.as_ref()).await;
    let info = operations::info(&path).await?;
    let (_, url) = compare_base(&info, &target);

    // (left file, left title) and (right file, right title).
    let side = |label: String, bytes: Option<Vec<u8>>| -> Result<(String, String), CommandError> {
        let file = ext_tools::write_readonly(&dir, &ext_tools::titled_name(&target, &label), &bytes.unwrap_or_default())?;
        Ok((file.to_string_lossy().into_owned(), format!("{name} ({label})")))
    };
    let wc_side = (working.to_string_lossy().into_owned(), tr!("{name} (工作副本)", name));
    let (left, right) = match (rev, rev_a) {
        (_, Some(a)) => {
            let left = side(format!("r{a}"), call.finish(cat_at(&path, &call.session, &url, a).await).await?)?;
            let right = match rev_b.unwrap_or(Side::Working) {
                Side::Working => wc_side,
                Side::Revision(b) => side(format!("r{b}"), call.finish(cat_at(&path, &call.session, &url, b).await).await?)?,
            };
            (left, right)
        }
        (Some(n), None) => {
            let before = if n > 1 { call.finish(cat_at(&path, &call.session, &url, n - 1).await).await? } else { None };
            let after = call.finish(cat_at(&path, &call.session, &url, n).await).await?;
            (side(format!("r{}", n.saturating_sub(1)), before)?, side(format!("r{n}"), after)?)
        }
        (None, None) => {
            let t = normalize_diff_target(&target);
            let base = execute_svn_bytes(&["cat", "-r", "BASE", "--", t.as_str()], Some(&path)).await.ok();
            let number = execute_svn(&["info", "--show-item", "revision", "--", t.as_str()], Some(&path))
                .await
                .ok()
                .map(|r| r.trim().to_string())
                .filter(|r| !r.is_empty())
                .map(|r| format!("r{r}"))
                .unwrap_or_else(|| "BASE".into());
            (side(number, base)?, wc_side)
        }
    };
    let vars = Vars { left: left.0.clone(), right: right.0.clone(), left_title: left.1, right_title: right.1, ..Vars::default() };
    let settings = settings_of(ctx);
    let report = ext_tools_detect().await?;
    let launch = ext_tools::resolve_launch(&settings, Kind::Diff, tool.as_deref(), &report, &vars)?;
    let started = launch.clone();
    tokio::task::spawn_blocking(move || ext_tools::spawn_detached(&started))
        .await
        .map_err(|e| CommandError::other(e.to_string()))??;
    Ok(Opened { tool: launch.tool_name, program: launch.program, left: Some(left.0), right: Some(right.0) })
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct ExtMerged {
    pub tool: String,
    pub exit_code: Option<i32>,
    /// Conflict markers (`<<<<<<<` lines) left in the result file.
    pub remaining: u32,
    /// The 1-based lines of those markers.
    pub marker_lines: Vec<u32>,
    /// The result file differs from what it was before the tool ran.
    pub file_changed: bool,
    /// The conflict file as it was before (kind `extmerge`).
    pub snapshot_id: Option<String>,
}

/// Resolve a text conflict in an external three-way merge tool and wait until it closes. The
/// conflict file is stored first (kind `extmerge`). The result is written to the working file; the
/// remaining conflict markers are counted, and the conflict is NOT marked resolved (use
/// `svn_resolve_working`).
pub async fn ext_tool_merge(ctx: &Ctx, path: String, target: String, tool: Option<String>) -> Result<ExtMerged, CommandError> {
    validate_wc_path(&path)?;
    check_targets(std::slice::from_ref(&target))?;
    // A full status: the helper files (`.mine`, `.rN`) are matched to the conflict from the whole list.
    let entries = operations::status(&path).await?;
    let entry = entries
        .iter()
        .find(|e| e.path.trim_start_matches("./") == target.trim_start_matches("./"))
        .filter(|e| e.conflict_kinds.iter().any(|k| k == "text") || e.conflict_kind.as_deref() == Some("text"));
    let Some(entry) = entry else {
        return Err(SvnError::Refused(tr!("{target} 没有文本冲突，不能用外部工具三方合并", target)).into());
    };
    let Some((base, mine, theirs)) = ext_tools::classify_conflict_files(&target, &entry.conflict_files) else {
        return Err(SvnError::Refused(tr!("找不到 {target} 的基础、我的、服务器的三份文件，不能三方合并", target)).into());
    };
    let full = |rel: &str| Path::new(&path).join(rel).to_string_lossy().into_owned();
    let name = target.rsplit('/').next().unwrap_or(&target).to_string();
    let vars = Vars {
        base: full(&base),
        mine: full(&mine),
        theirs: full(&theirs),
        merged: full(&target),
        left_title: tr!("{name} (我的)", name),
        right_title: tr!("{name} (服务器的)", name),
        ..Vars::default()
    };
    for file in [&vars.base, &vars.mine, &vars.theirs] {
        if !Path::new(file).is_file() {
            return Err(SvnError::Refused(tr!("{file} 不见了，不能三方合并", file)).into());
        }
    }
    let settings = settings_of(ctx);
    let report = ext_tools_detect().await?;
    let launch = ext_tools::resolve_launch(&settings, Kind::Merge, tool.as_deref(), &report, &vars)?;

    let env = snapshot_env(ctx);
    let mut planned = capture::plan_current(&path, std::slice::from_ref(&target)).await?;
    for p in &mut planned {
        // The marker file is stored as plain content; a restore must not resolve anything.
        p.status = "modified".into();
        p.conflict_kind = None;
    }
    let cap = capture::begin(&env, &path, "extmerge", tr!("用 {tool_name} 解决 {target}", tool_name = launch.tool_name, target), planned).await?;
    let before = crate::svn::conflict::sha256_hex(&std::fs::read(&vars.merged).unwrap_or_default());
    let run = launch.clone();
    let waited = tokio::task::spawn_blocking(move || ext_tools::run_and_wait(&run)).await;
    let exit_code = match waited {
        Ok(Ok(code)) => code,
        Ok(Err(e)) => {
            capture::abandon(cap);
            return Err(e);
        }
        Err(e) => {
            capture::abandon(cap);
            return Err(CommandError::other(e.to_string()));
        }
    };
    let snapshot_id = capture::finish(&env, &path, cap, |_| true);
    let data = std::fs::read(&vars.merged).unwrap_or_default();
    let marker_lines = ext_tools::conflict_marker_lines(&String::from_utf8_lossy(&data));
    Ok(ExtMerged {
        tool: launch.tool_name,
        exit_code,
        remaining: marker_lines.len() as u32,
        marker_lines,
        file_changed: crate::svn::conflict::sha256_hex(&data) != before,
        snapshot_id,
    })
}

/// "Try it" for a custom command: open it on two small temp text files (for `merge`, on a base, mine,
/// theirs and result file) without waiting for it. Nothing in the working copy is touched.
pub async fn ext_tool_try(command: String, kind: String) -> Result<Opened, CommandError> {
    let kind = match kind.as_str() {
        "diff" => Kind::Diff,
        "merge" => Kind::Merge,
        other => return Err(CommandError::other(tr!("kind 只能是 diff 或 merge：{other}", other))),
    };
    ext_tools::validate_custom(&command, kind)?;
    let dir = ext_tools::new_temp_dir()?;
    let put = |name: &str, text: &str, readonly: bool| -> Result<String, CommandError> {
        let file = if readonly {
            ext_tools::write_readonly(&dir, name, text.as_bytes())?
        } else {
            let f = dir.join(name);
            std::fs::write(&f, text).map_err(|e| CommandError::other(tr!("无法写入临时文件：{e}", e)))?;
            f
        };
        Ok(file.to_string_lossy().into_owned())
    };
    let left = put(&tr!("示例 (左).txt"), &tr!("第一行\n第二行\n第三行\n"), true)?;
    let right = put(&tr!("示例 (右).txt"), &tr!("第一行\n第二行改过\n第三行\n第四行\n"), true)?;
    let vars = Vars {
        left: left.clone(),
        right: right.clone(),
        left_title: tr!("示例 (左)"),
        right_title: tr!("示例 (右)"),
        base: put(&tr!("示例 base.txt"), &tr!("第一行\n第二行\n第三行\n"), true)?,
        mine: put(&tr!("示例 mine.txt"), &tr!("第一行\n第二行改过\n第三行\n"), true)?,
        theirs: put(&tr!("示例 theirs.txt"), &tr!("第一行\n第二行\n第三行\n第四行\n"), true)?,
        merged: put(&tr!("示例 merged.txt"), &tr!("第一行\n第二行改过\n第三行\n第四行\n"), false)?,
    };
    let launch = ext_tools::build_custom_command(&command, kind, &vars)?;
    let started = launch.clone();
    let spawned = tokio::task::spawn_blocking(move || ext_tools::spawn_detached(&started));
    spawned.await.map_err(|e| CommandError::other(e.to_string()))??;
    Ok(Opened { tool: launch.tool_name, program: launch.program, left: Some(left), right: Some(right) })
}

/// Mark conflicted files resolved with the working file as it is (`svn resolve --accept working`).
pub async fn svn_resolve_working(ctx: &Ctx, path: String, files: Vec<String>) -> Result<ResolveResult, CommandError> {
    validate_wc_path(&path)?;
    let (result, _) = snapshot::protect::resolve(&snapshot_env(ctx), &path, &files, "working", true).await?;
    Ok(result)
}
