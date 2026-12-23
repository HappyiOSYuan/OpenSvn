// OpenSvn original code. The files of a repository's `hooks/` directory: list, read, syntax
// check (never running the script), save with a backup, restore, delete, switch off and on.
//
// Only single names directly inside `hooks/` are accepted, and nothing is written through a
// symbolic link that leads outside it.

use std::path::{Path, PathBuf};

use serde::Serialize;
use similar::TextDiff;

use super::env::Env;
use super::hook_defaults;
use super::hooks::{self, bad};
use super::node::{NodeResult, RUN_TIMEOUT};
use super::repos::require_repo;
use crate::svn::conflict::sha256_hex;
use crate::svn::error::{CommandError, ErrorKind};

pub const STANDARD: [&str; 9] = [
    "start-commit",
    "pre-commit",
    "post-commit",
    "pre-revprop-change",
    "post-revprop-change",
    "pre-lock",
    "post-lock",
    "pre-unlock",
    "post-unlock",
];

/// The hooks whose SVN sample calls programs that are not there.
const BROKEN_SAMPLES: [&str; 6] = ["start-commit", "pre-commit", "post-commit", "post-revprop-change", "post-lock", "post-unlock"];

const EDIT_LIMIT: u64 = 1024 * 1024;
const BOM: &[u8] = b"\xef\xbb\xbf";

/// What the file system says about one entry of `hooks/`.
#[derive(Debug, Clone, Default)]
struct Raw {
    name: String,
    symlink: bool,
    /// A symbolic link that leads out of `hooks/` (or nowhere).
    outside: bool,
    /// The file a link inside `hooks/` points at.
    target: Option<PathBuf>,
    dir: bool,
    binary: bool,
    size: Option<u64>,
    modified: Option<i64>,
    mode: Option<u32>,
}

fn has_nul(path: &Path) -> bool {
    use std::io::Read;
    let mut head = Vec::new();
    std::fs::File::open(path)
        .and_then(|f| f.take(65536).read_to_end(&mut head))
        .map(|_| head.contains(&0))
        .unwrap_or(true)
}

fn inspect_local(env: &Env, hooks_dir: &Path) -> NodeResult<Vec<Raw>> {
    let home = std::fs::canonicalize(hooks_dir).map_err(|e| CommandError::other(tr!("无法读取 hooks 目录：{e}", e)))?;
    let mut out = Vec::new();
    for entry in env.node.list_dir(hooks_dir)? {
        let path = hooks_dir.join(&entry.name);
        let Ok(link) = std::fs::symlink_metadata(&path) else { continue };
        let mut raw = Raw { name: entry.name, symlink: link.file_type().is_symlink(), ..Raw::default() };
        if raw.symlink {
            match std::fs::canonicalize(&path) {
                Ok(t) if t.starts_with(&home) => raw.target = Some(t),
                _ => raw.outside = true,
            }
        }
        // Nothing is read through a link that leaves the directory.
        if !raw.outside {
            if let Ok(meta) = std::fs::metadata(&path) {
                raw.dir = meta.is_dir();
                raw.size = Some(meta.len());
                raw.modified = meta.modified().ok().and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok()).map(|d| d.as_secs() as i64);
                raw.mode = env.node.file_mode(&path);
                raw.binary = meta.is_file() && has_nul(&path);
            }
        }
        out.push(raw);
    }
    Ok(out)
}

/// One `sh` run that describes every entry (a remote node: one round trip).
const INSPECT_SH: &str = r##"cd "$1" || exit 2
H=$(pwd -P)
for f in * .[!.]*; do
  [ -e "$f" ] || [ -L "$f" ] || continue
  l=0; o=0; t=; d=0; b=0; s=
  if [ -L "$f" ]; then
    l=1
    t=$(readlink -f "./$f" 2>/dev/null)
    case "$t" in
      "$H"/*) [ -e "$f" ] || { o=1; t=; } ;;
      *) o=1; t= ;;
    esac
  fi
  if [ "$o" = 0 ]; then
    [ -d "./$f" ] && d=1
    s=$(stat -L -c '%s %Y %a' "./$f" 2>/dev/null || stat -L -f '%z %m %Lp' "./$f" 2>/dev/null)
    if [ -f "./$f" ]; then
      x=$(head -c 65536 "./$f" 2>/dev/null | wc -c)
      y=$(head -c 65536 "./$f" 2>/dev/null | LC_ALL=C tr -d '\000' | wc -c)
      [ "$x" -eq "$y" ] || b=1
    fi
  fi
  printf '%s\t%s\t%s\t%s\t%s\t%s\t%s\n' "$l" "$o" "$d" "$b" "$s" "$t" "$f"
done
"##;

fn inspect_sh(env: &Env, hooks_dir: &Path) -> NodeResult<Vec<Raw>> {
    let mut dir = hooks_dir.to_string_lossy().into_owned();
    if cfg!(windows) {
        dir = dir.replace('\\', "/");
    }
    let args: Vec<String> = ["-c", INSPECT_SH, "sh", &dir].iter().map(|s| s.to_string()).collect();
    let out = env.node.run(Path::new("/bin/sh"), &args, None, RUN_TIMEOUT, &mut |_| {})?;
    if !out.success() {
        return Err(CommandError::other(tr!("无法读取 hooks 目录：{error}", error = out.failure_text())));
    }
    let mut list: Vec<Raw> = out
        .stdout
        .lines()
        .filter_map(|line| {
            let p: Vec<&str> = line.splitn(7, '\t').collect();
            if p.len() != 7 {
                return None;
            }
            let mut stat = p[4].split_whitespace();
            Some(Raw {
                name: p[6].to_string(),
                symlink: p[0] == "1",
                outside: p[1] == "1",
                target: (!p[5].is_empty()).then(|| PathBuf::from(p[5])),
                dir: p[2] == "1",
                binary: p[3] == "1",
                size: stat.next().and_then(|v| v.parse().ok()),
                modified: stat.next().and_then(|v| v.parse().ok()),
                mode: stat.next().and_then(|v| u32::from_str_radix(v, 8).ok()),
            })
        })
        .collect();
    list.sort_by(|a, b| a.name.cmp(&b.name));
    Ok(list)
}

fn inspect(env: &Env, hooks_dir: &Path) -> NodeResult<Vec<Raw>> {
    let mut list = if env.node.is_local() { inspect_local(env, hooks_dir)? } else { inspect_sh(env, hooks_dir)? };
    // Temporary files of an atomic write are not part of the directory.
    list.retain(|r| !(r.name.starts_with('.') && r.name.contains(".opensvn-tmp")));
    Ok(list)
}

fn hooks_dir(env: &Env, repo: &str) -> NodeResult<PathBuf> {
    Ok(require_repo(env, repo)?.join("hooks"))
}

fn check_name(env: &Env, name: &str) -> Result<(), CommandError> {
    let windows = env.node.platform() == "windows";
    if name.is_empty()
        || name == "."
        || name.len() > 200
        || name.contains("..")
        || name.contains(['/', '\\'])
        || (windows && name.contains(':'))
        || name.chars().any(char::is_control)
    {
        return Err(bad(tr!("文件名无效：{name}", name = format!("{name:?}"))));
    }
    Ok(())
}

/// `pre-commit.bat` -> `pre-commit` on a Windows node.
fn stem<'a>(env: &Env, name: &'a str) -> &'a str {
    if env.node.platform() == "windows" {
        for ext in hooks::extensions("windows") {
            if name.len() > ext.len() && name.is_char_boundary(name.len() - ext.len()) {
                let (head, tail) = name.split_at(name.len() - ext.len());
                if tail.eq_ignore_ascii_case(ext) {
                    return head;
                }
            }
        }
    }
    name
}

/// `standard`, `opensvn`, `original`, `template`, `backup` or `other`, and the hook it belongs to.
fn classify(env: &Env, name: &str) -> (&'static str, Option<String>) {
    let standard = |s: &str| STANDARD.contains(&s);
    if name.contains(".bak-") {
        return ("backup", None);
    }
    if name.ends_with(".tmpl") {
        return ("template", None);
    }
    if name.starts_with("opensvn-") {
        return ("opensvn", None);
    }
    if let Some(live) = name.strip_suffix(".disabled") {
        let s = stem(env, live);
        let hook = standard(s.strip_suffix(".local").unwrap_or(s)).then(|| s.to_string());
        return ("other", hook);
    }
    let s = stem(env, name);
    if standard(s) {
        return ("standard", Some(s.to_string()));
    }
    if s.strip_suffix(".local").map(standard).unwrap_or(false) {
        return ("original", Some(s.to_string()));
    }
    ("other", None)
}

#[derive(Debug, Clone, Serialize)]
pub struct HookEntry {
    pub name: String,
    /// The hook this file belongs to (`pre-commit`, `pre-commit.local`).
    pub hook: Option<String>,
    pub kind: String,
    pub exists: bool,
    pub size: Option<u64>,
    /// Seconds since 1970.
    pub modified: Option<i64>,
    /// svn (or OpenSvn's hook) runs it.
    pub enabled: bool,
    /// Switched off by renaming (`.disabled`).
    pub disabled: bool,
    pub executable: Option<bool>,
    pub text: bool,
    pub editable: bool,
    pub deletable: bool,
    pub symlink: bool,
    /// Written by OpenSvn (edits are noticed before OpenSvn writes it again).
    pub opensvn: bool,
    /// Still the SVN sample, unchanged (line endings aside), of a hook whose sample fails.
    pub sample: bool,
}

#[derive(Debug, Clone, Serialize)]
pub struct HookFiles {
    pub platform: String,
    pub hooks_dir: String,
    pub files: Vec<HookEntry>,
}

fn written_by_opensvn(env: &Env, path: &Path, raw: &Raw) -> bool {
    if raw.name.starts_with("opensvn-") {
        return true;
    }
    // Only small standard hooks can be OpenSvn's chain.
    !raw.outside
        && !raw.dir
        && raw.size.map(|s| s < 64 * 1024).unwrap_or(false)
        && matches!(classify(env, &raw.name).0, "standard" | "other")
        && hooks::file_text(env, path)
            .map(|t| t.contains(hooks::CHAIN_MARKER) || t.contains(super::hook_message::POST_MARKER) || t.contains(super::hook_scripts::HOOK_MARKER))
            .unwrap_or(false)
}

fn entry(env: &Env, dir: &Path, raw: &Raw) -> HookEntry {
    let (kind, hook) = classify(env, &raw.name);
    let executable = (env.node.platform() != "windows").then(|| raw.mode.map(|m| m & 0o111 != 0)).flatten();
    let text = !raw.dir && !raw.binary && !raw.outside;
    let small = raw.size.map(|s| s <= EDIT_LIMIT).unwrap_or(false);
    HookEntry {
        opensvn: written_by_opensvn(env, &dir.join(&raw.name), raw),
        hook,
        kind: kind.into(),
        exists: true,
        size: raw.size,
        modified: raw.modified,
        enabled: match kind {
            "standard" => true,
            "original" => executable != Some(false),
            _ => false,
        },
        disabled: raw.name.ends_with(".disabled"),
        executable,
        text,
        editable: text && small && kind != "backup",
        deletable: !raw.dir && !raw.outside && kind != "standard" && kind != "opensvn",
        symlink: raw.symlink,
        sample: false,
        name: raw.name.clone(),
    }
}

/// The hook whose sample `name` could be: `pre-commit` for `pre-commit`, `pre-commit.local` and
/// their `.disabled` forms (the same for post-commit); None for everything whose sample does no harm.
fn sample_hook<'a>(env: &Env, name: &'a str) -> Option<&'a str> {
    let s = stem(env, name.strip_suffix(".disabled").unwrap_or(name));
    let hook = match s.strip_suffix(".local") {
        Some(hook @ ("pre-commit" | "post-commit")) => hook,
        Some(_) => return None,
        None => s,
    };
    BROKEN_SAMPLES.contains(&hook).then_some(hook)
}

fn is_sample(env: &Env, dir: &Path, raws: &[Raw], raw: &Raw) -> bool {
    let Some(hook) = sample_hook(env, &raw.name) else { return false };
    let template = format!("{hook}.tmpl");
    let Some(tmpl) = raws.iter().find(|r| r.name == template) else { return false };
    let plain = |r: &Raw| !r.dir && !r.outside && !r.symlink && r.size.is_some_and(|s| s < 64 * 1024);
    // Line endings differ by at most a few hundred bytes: other sizes need no reading.
    if !plain(raw) || !plain(tmpl) || raw.size.unwrap_or(0).abs_diff(tmpl.size.unwrap_or(0)) > 500 {
        return false;
    }
    let text = |name: &str| env.node.read(&dir.join(name)).ok().map(|b| String::from_utf8_lossy(&b).replace("\r\n", "\n"));
    text(&raw.name).is_some_and(|a| text(&template) == Some(a))
}

pub fn list(env: &Env, repo: &str) -> NodeResult<HookFiles> {
    let dir = hooks_dir(env, repo)?;
    let raws = inspect(env, &dir)?;
    let mut files: Vec<HookEntry> = raws
        .iter()
        .filter(|r| !r.dir)
        .map(|r| HookEntry { sample: is_sample(env, &dir, &raws, r), ..entry(env, &dir, r) })
        .collect();
    let windows = env.node.platform() == "windows";
    for hook in STANDARD {
        if files.iter().any(|f| f.kind == "standard" && f.hook.as_deref() == Some(hook)) {
            continue;
        }
        files.push(HookEntry {
            name: if windows { format!("{hook}.bat") } else { hook.to_string() },
            hook: Some(hook.to_string()),
            kind: "standard".into(),
            exists: false,
            size: None,
            modified: None,
            enabled: false,
            disabled: false,
            executable: None,
            text: true,
            editable: true,
            deletable: false,
            symlink: false,
            opensvn: false,
            sample: false,
        });
    }
    let order = |f: &HookEntry| {
        let group = ["standard", "opensvn", "original", "other", "template", "backup"].iter().position(|k| *k == f.kind).unwrap_or(9);
        let hook = f.hook.as_deref().and_then(|h| STANDARD.iter().position(|s| *s == h)).unwrap_or(9);
        (group, hook, f.name.clone())
    };
    files.sort_by_key(order);
    Ok(HookFiles { platform: env.node.platform().into(), hooks_dir: env.shown(&dir), files })
}

// ------------------------------------------------------------------ reading and writing

struct Current {
    raw: Option<Raw>,
    /// Where reading and writing goes (a link inside `hooks/` is followed).
    path: PathBuf,
    bytes: Option<Vec<u8>>,
}

fn current(env: &Env, dir: &Path, name: &str) -> NodeResult<Current> {
    check_name(env, name)?;
    let raw = inspect(env, dir)?.into_iter().find(|r| r.name == name);
    let mut path = dir.join(name);
    let mut bytes = None;
    if let Some(r) = &raw {
        if r.outside {
            return Err(bad(tr!("{name} 是指向 hooks 目录外面的链接，OpenSvn 不读也不写它。", name)));
        }
        if r.dir {
            return Err(bad(tr!("{name} 是一个目录", name)));
        }
        if let Some(t) = &r.target {
            path = t.clone();
        }
        if r.size.map(|s| s <= EDIT_LIMIT).unwrap_or(false) {
            bytes = Some(env.node.read(&path)?);
        }
    }
    Ok(Current { raw, path, bytes })
}

/// The text of a file that can be edited: (content with `\n`, crlf, bom); the reason otherwise.
fn decode(bytes: &[u8]) -> Result<(String, bool, bool), String> {
    if bytes.contains(&0) {
        return Err(tr!("这是二进制文件，不能编辑"));
    }
    let bom = bytes.starts_with(BOM);
    let body = if bom { &bytes[BOM.len()..] } else { bytes };
    let text = std::str::from_utf8(body).map_err(|_| tr!("文件不是 UTF-8 编码，在这里编辑会弄坏它"))?;
    let lines = text.matches('\n').count();
    let crlf = lines > 0 && text.matches("\r\n").count() * 2 > lines;
    Ok((if crlf { text.replace("\r\n", "\n") } else { text.to_string() }, crlf, bom))
}

/// The bytes a save writes: the line endings and BOM of the file being replaced.
fn encode(env: &Env, name: &str, content: &str, old: Option<&[u8]>) -> Vec<u8> {
    let (crlf, bom) = match old.and_then(|b| decode(b).ok()) {
        Some((_, crlf, bom)) => (crlf, bom),
        None => {
            let lower = name.to_ascii_lowercase();
            (env.node.platform() == "windows" && (lower.ends_with(".bat") || lower.ends_with(".cmd")), false)
        }
    };
    let mut text = content.trim_start_matches('\u{feff}').replace("\r\n", "\n");
    if crlf {
        text = text.replace('\n', "\r\n");
    }
    let mut out = if bom { BOM.to_vec() } else { Vec::new() };
    out.extend_from_slice(text.as_bytes());
    out
}

#[derive(Debug, Clone, Serialize)]
pub struct HookContent {
    pub name: String,
    pub exists: bool,
    /// With `\n` line endings and without a BOM; none when the file cannot be edited.
    pub content: Option<String>,
    pub sha256: Option<String>,
    pub size: u64,
    pub editable: bool,
    pub reason: Option<String>,
    /// `lf` or `crlf`: what a save keeps.
    pub newline: String,
    pub bom: bool,
}

pub fn read(env: &Env, repo: &str, name: &str) -> NodeResult<HookContent> {
    let dir = hooks_dir(env, repo)?;
    let cur = current(env, &dir, name)?;
    let mut out = HookContent {
        name: name.to_string(),
        exists: cur.raw.is_some(),
        content: None,
        sha256: cur.bytes.as_deref().map(sha256_hex),
        size: cur.raw.as_ref().and_then(|r| r.size).unwrap_or(0),
        editable: false,
        reason: None,
        newline: "lf".into(),
        bom: false,
    };
    let decoded = match (&cur.raw, &cur.bytes) {
        (None, _) => {
            let crlf = encode(env, name, "\n", None).ends_with(b"\r\n");
            Ok((String::new(), crlf, false))
        }
        (Some(_), Some(bytes)) => decode(bytes),
        (Some(_), None) => Err(tr!("文件超过 1 MB，不能在这里编辑")),
    };
    match decoded {
        Ok((content, crlf, bom)) => {
            out.editable = classify(env, name).0 != "backup";
            out.reason = (!out.editable).then(|| tr!("备份文件只能查看和恢复"));
            out.content = Some(content);
            out.newline = if crlf { "crlf".into() } else { "lf".into() };
            out.bom = bom;
        }
        Err(reason) => out.reason = Some(reason.to_string()),
    }
    Ok(out)
}

// ------------------------------------------------------------------ syntax check

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct SyntaxError {
    pub line: Option<u32>,
    /// What the shell said.
    pub message: String,
    /// That line of the script.
    pub source: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct Check {
    pub checkable: bool,
    /// No syntax errors found (also true when it cannot be checked).
    pub ok: bool,
    /// Why it cannot be checked.
    pub reason: Option<String>,
    pub errors: Vec<SyntaxError>,
    /// Things that will stop the hook from running although the syntax is fine.
    pub warnings: Vec<String>,
}

fn line_number(message: &str) -> Option<u32> {
    let digits = |s: &str| s.chars().take_while(char::is_ascii_digit).collect::<String>().parse().ok();
    if let Some(at) = message.find("line ") {
        return digits(&message[at + 5..]);
    }
    // dash: `sh: 3: Syntax error: ...`
    message.split(": ").nth(1).and_then(digits)
}

/// The shell of the `#!` line, or why the script cannot be checked.
fn shell_of(text: &str) -> Result<&'static str, String> {
    let Some(first) = text.lines().next().and_then(|l| l.strip_prefix("#!")) else {
        return Err(tr!("第一行没有 #!，不知道用什么解释器"));
    };
    let mut words = first.split_whitespace();
    let mut program = words.next().unwrap_or("").rsplit('/').next().unwrap_or("");
    if program == "env" {
        program = words.find(|w| !w.starts_with('-') && !w.contains('=')).unwrap_or("");
    }
    match program {
        "sh" | "dash" => Ok("/bin/sh"),
        "bash" => Ok("/bin/bash"),
        other => Err(tr!("只能检查 sh 和 bash 脚本，不检查 {other}", other)),
    }
}

/// `sh -n` / `bash -n` with the script on stdin: parsed, never run.
pub(super) fn check_bytes(env: &Env, bytes: &[u8]) -> NodeResult<Check> {
    let mut check = Check { checkable: false, ok: true, reason: None, errors: vec![], warnings: vec![] };
    if env.node.platform() == "windows" {
        check.reason = Some(tr!("Windows 上的脚本不做语法检查"));
        return Ok(check);
    }
    let body = bytes.strip_prefix(BOM).unwrap_or(bytes);
    let text = String::from_utf8_lossy(body);
    let shell = match shell_of(&text) {
        Ok(s) => s,
        Err(reason) => {
            check.reason = Some(reason);
            return Ok(check);
        }
    };
    if bytes.starts_with(BOM) {
        check.warnings.push(tr!("文件开头有 BOM，系统会认不出 #! 这一行，钩子无法运行"));
    }
    if text.lines().next().is_some() && text.split('\n').next().is_some_and(|l| l.ends_with('\r')) {
        check.warnings.push(tr!("换行是 CRLF，Unix 上钩子无法运行"));
    }
    let out = env.node.run(Path::new(shell), &["-n".to_string()], Some(body), RUN_TIMEOUT, &mut |_| {})?;
    check.checkable = true;
    check.ok = out.success();
    if !check.ok {
        let lines: Vec<&str> = text.split('\n').collect();
        for message in out.stderr.lines().filter(|l| !l.trim().is_empty()) {
            // bash repeats the offending line after the message: `sh: line 2: `fi'`.
            if !check.errors.is_empty() && message.split(": ").last().is_some_and(|m| m.starts_with('`')) {
                continue;
            }
            let line = line_number(message);
            let source = line.and_then(|n| lines.get((n as usize).checked_sub(1)?)).map(|l| l.trim_end_matches('\r').to_string());
            check.errors.push(SyntaxError { line, message: message.to_string(), source });
        }
    }
    Ok(check)
}

pub fn check(env: &Env, repo: &str, name: &str, content: &str) -> NodeResult<Check> {
    let dir = hooks_dir(env, repo)?;
    let cur = current(env, &dir, name)?;
    check_bytes(env, &encode(env, name, content, cur.bytes.as_deref()))
}

#[derive(Debug, Clone, Serialize)]
pub struct FilePreview {
    pub name: String,
    pub exists: bool,
    /// Give this to `hook_file_save` as `baseSha256`.
    pub base_sha256: Option<String>,
    pub changed: bool,
    /// Unified diff, empty when nothing changes.
    pub diff: String,
    pub check: Check,
}

pub fn preview(env: &Env, repo: &str, name: &str, content: &str) -> NodeResult<FilePreview> {
    let dir = hooks_dir(env, repo)?;
    let cur = current(env, &dir, name)?;
    let new = encode(env, name, content, cur.bytes.as_deref());
    let old_text = cur.bytes.as_deref().and_then(|b| decode(b).ok()).map(|d| d.0).unwrap_or_default();
    let new_text = content.replace("\r\n", "\n");
    let changed = cur.bytes.as_deref() != Some(new.as_slice());
    let diff = if old_text == new_text {
        String::new()
    } else {
        TextDiff::from_lines(&old_text, &new_text)
            .unified_diff()
            .context_radius(3)
            .header(&tr!("{name}（当前）", name), &tr!("{name}（保存后）", name))
            .to_string()
    };
    Ok(FilePreview {
        name: name.to_string(),
        exists: cur.raw.is_some(),
        base_sha256: cur.bytes.as_deref().map(sha256_hex),
        changed,
        diff,
        check: check_bytes(env, &new)?,
    })
}

#[derive(Debug, Clone, Serialize)]
pub struct SaveResult {
    /// False: the syntax check failed and nothing was written.
    pub saved: bool,
    pub check: Check,
    pub sha256: Option<String>,
    /// The copy of the previous content.
    pub backup: Option<String>,
}

fn changed_under_us(name: &str) -> CommandError {
    CommandError::with_kind(ErrorKind::AuthzChanged, tr!("{name} 在打开之后被别人改过了，请重新打开再改。", name))
}

/// The mode of a file that did not exist: hooks svn (or the chain) runs must be executable.
fn new_mode(env: &Env, name: &str) -> u32 {
    match classify(env, name).0 {
        "standard" | "original" => 0o755,
        _ => 0o644,
    }
}

pub fn save(env: &Env, repo: &str, name: &str, content: &str, base_sha: Option<&str>, allow_errors: bool) -> NodeResult<SaveResult> {
    let dir = hooks_dir(env, repo)?;
    let cur = current(env, &dir, name)?;
    if classify(env, name).0 == "backup" {
        return Err(bad(tr!("备份文件不能直接修改，可以把它恢复回去")));
    }
    if let Some(bytes) = &cur.bytes {
        decode(bytes).map_err(bad)?;
    } else if cur.raw.is_some() {
        return Err(bad(tr!("文件超过 1 MB，不能在这里编辑")));
    }
    if cur.bytes.as_deref().map(sha256_hex).as_deref() != base_sha {
        return Err(changed_under_us(name));
    }
    let data = encode(env, name, content, cur.bytes.as_deref());
    if data.len() as u64 > EDIT_LIMIT {
        return Err(bad(tr!("内容超过 1 MB")));
    }
    let check = check_bytes(env, &data)?;
    if !check.ok && !allow_errors {
        return Ok(SaveResult { saved: false, check, sha256: None, backup: None });
    }
    env.node.mkdir_all(&dir)?;
    let backup = match &cur.raw {
        Some(_) => Some(hooks::backup_file(env, &dir, name)?),
        None => None,
    };
    env.node.write_atomic(&cur.path, &data)?;
    if cur.raw.is_none() {
        env.node.set_mode(&cur.path, new_mode(env, name))?;
    }
    Ok(SaveResult { saved: true, check, sha256: Some(sha256_hex(&data)), backup })
}

#[derive(Debug, Clone, Serialize)]
pub struct Backup {
    /// The backup's file name in `hooks/`.
    pub id: String,
    pub size: Option<u64>,
    /// When the backup was made (`YYYYMMDD-HHMMSS`, server time).
    pub created: String,
}

/// Newest first.
pub fn backups(env: &Env, repo: &str, name: &str) -> NodeResult<Vec<Backup>> {
    let dir = hooks_dir(env, repo)?;
    check_name(env, name)?;
    let prefix = format!("{name}.bak-");
    let mut list: Vec<Backup> = inspect(env, &dir)?
        .into_iter()
        .filter(|r| !r.dir && !r.outside && r.name.starts_with(&prefix))
        .map(|r| Backup { created: hooks::backup_key(&r.name[prefix.len()..]).0, size: r.size, id: r.name })
        .collect();
    list.sort_by_key(|b| hooks::backup_key(&b.id[prefix.len()..]));
    list.reverse();
    Ok(list)
}

pub fn restore(env: &Env, repo: &str, name: &str, id: &str) -> NodeResult<HookContent> {
    let dir = hooks_dir(env, repo)?;
    if !backups(env, repo, name)?.iter().any(|b| b.id == id) {
        return Err(CommandError::with_kind(ErrorKind::NotFound, tr!("没有这个备份：{id}", id)));
    }
    let cur = current(env, &dir, name)?;
    // Read first: making a backup of the current content may prune the one being restored.
    let source = current(env, &dir, id)?;
    let data = match source.bytes {
        Some(b) => b,
        None => env.node.read(&source.path)?,
    };
    let mode = source.raw.and_then(|r| r.mode);
    if cur.raw.is_some() {
        hooks::backup_file(env, &dir, name)?;
    }
    env.node.write_atomic(&cur.path, &data)?;
    if cur.raw.is_none() {
        let wanted = new_mode(env, name);
        env.node.set_mode(&cur.path, if wanted == 0o755 { wanted } else { mode.unwrap_or(wanted) })?;
    }
    read(env, repo, name)
}

pub fn delete(env: &Env, repo: &str, name: &str) -> NodeResult<HookFiles> {
    let dir = hooks_dir(env, repo)?;
    check_name(env, name)?;
    let Some(raw) = inspect(env, &dir)?.into_iter().find(|r| r.name == name) else {
        return Err(CommandError::with_kind(ErrorKind::NotFound, tr!("没有文件 {name}", name)));
    };
    let e = entry(env, &dir, &raw);
    if !e.deletable {
        return Err(bad(tr!("{name} 不能删除（标准钩子、OpenSvn 写的文件、目录和指向外面的链接都不删）", name)));
    }
    // A deleted backup is not backed up again.
    if e.kind != "backup" {
        hooks::backup_file(env, &dir, name)?;
    }
    env.node.remove_file(&dir.join(name))?;
    list(env, repo)
}

// ------------------------------------------------------------------ switching off and on
//
// svn runs any hook file that is there, and one without the execute bit makes every commit
// fail (svn 1.14.5: "exit code 255"), so switching off renames the file.

/// The file names of a hook (`pre-commit`; with the extensions on Windows).
fn variants(env: &Env, name: &str) -> Result<Vec<String>, CommandError> {
    check_name(env, name)?;
    let s = stem(env, name);
    if !STANDARD.contains(&s.strip_suffix(".local").unwrap_or(s)) {
        return Err(bad(tr!("只能启用或停用标准钩子：{name}", name)));
    }
    Ok(hooks::extensions(env.node.platform()).iter().map(|ext| format!("{s}{ext}")).collect())
}

pub fn disable(env: &Env, repo: &str, name: &str) -> NodeResult<HookFiles> {
    let dir = hooks_dir(env, repo)?;
    let names = variants(env, name)?;
    let present: Vec<String> = inspect(env, &dir)?.into_iter().map(|r| r.name).collect();
    let mut found = false;
    for n in &names {
        let off = hooks::disabled_name(n);
        if !present.contains(n) {
            found |= present.contains(&off);
            continue;
        }
        found = true;
        // An older switched-off file makes way; nothing may stop the switching off.
        if present.contains(&off) {
            hooks::backup_file(env, &dir, &off)?;
        }
        env.node.rename(&dir.join(n), &dir.join(off))?;
    }
    if !found {
        return Err(CommandError::with_kind(ErrorKind::NotFound, tr!("没有钩子 {name}", name)));
    }
    list(env, repo)
}

pub fn enable(env: &Env, repo: &str, name: &str) -> NodeResult<HookFiles> {
    let dir = hooks_dir(env, repo)?;
    let names = variants(env, name)?;
    let all = inspect(env, &dir)?;
    let find = |n: &str| all.iter().find(|r| r.name == n);
    let off: Vec<&String> = names.iter().filter(|n| find(&hooks::disabled_name(n)).is_some()).collect();
    if let Some(n) = off.iter().find(|n| find(n).is_some()) {
        return Err(CommandError::with_kind(
            ErrorKind::TargetExists,
            tr!("{n} 已经存在，OpenSvn 不会覆盖它。请先处理这个文件再启用。", n),
        ));
    }
    let restore: Vec<&String> = if off.is_empty() { names.iter().filter(|n| find(n).is_some()).collect() } else { off.clone() };
    if restore.is_empty() {
        return Err(CommandError::with_kind(ErrorKind::NotFound, tr!("没有钩子 {name}", name)));
    }
    for n in restore {
        if !off.is_empty() {
            env.node.rename(&dir.join(hooks::disabled_name(n)), &dir.join(n))?;
        }
        if find(n).map(|r| !r.outside).unwrap_or(true) {
            env.node.set_executable(&dir.join(n))?;
        }
    }
    list(env, repo)
}

#[derive(Debug, Clone, Serialize)]
pub struct Failed {
    pub name: String,
    pub error: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct Replaced {
    pub replaced: Vec<String>,
    /// Hooks that are still the sample, with the reason.
    pub failed: Vec<Failed>,
    pub files: HookFiles,
}

/// Whether svn (or OpenSvn's hook) runs this entry: a `.local` script only runs behind OpenSvn's.
fn runs(files: &[HookEntry], f: &HookEntry) -> bool {
    if !f.enabled {
        return false;
    }
    let Some(front) = f.hook.as_deref().and_then(|h| h.strip_suffix(".local")) else { return true };
    files.iter().any(|x| x.kind == "standard" && x.hook.as_deref() == Some(front) && x.exists && x.opensvn)
}

/// Replace every running hook that is still a failing SVN sample with a script that works, all at
/// once (fixing one would only let the next one refuse). Each sample is backed up first and its
/// hook stays on. Anything the user has changed is left alone.
pub fn use_defaults(env: &Env, repo: &str) -> NodeResult<Replaced> {
    let dir = hooks_dir(env, repo)?;
    let files = list(env, repo)?.files;
    let platform = env.node.platform();
    let (mut replaced, mut failed) = (Vec::new(), Vec::new());
    for f in files.iter().filter(|f| f.sample && runs(&files, f)) {
        let Some(hook) = sample_hook(env, &f.name) else { continue };
        let mut script = hook_defaults::script(platform, hook);
        if platform == "windows" {
            script = script.replace('\n', "\r\n");
        }
        let path = dir.join(&f.name);
        let done = hooks::backup_file(env, &dir, &f.name)
            .and_then(|_| env.node.write_atomic(&path, script.as_bytes()))
            .and_then(|_| env.node.set_executable(&path));
        match done {
            Ok(()) => replaced.push(f.name.clone()),
            Err(e) => failed.push(Failed { name: f.name.clone(), error: e.message }),
        }
    }
    Ok(Replaced { replaced, failed, files: list(env, repo)? })
}

#[cfg(test)]
pub(super) fn listing_by_shell(env: &Env, dir: &Path) -> NodeResult<Vec<String>> {
    Ok(inspect_sh(env, dir)?
        .into_iter()
        .map(|r| format!("{} link={} out={} dir={} bin={} size={:?} mode={:?}", r.name, r.symlink, r.outside, r.dir, r.binary, r.size, r.mode))
        .collect())
}

#[cfg(test)]
pub(super) fn listing_by_fs(env: &Env, dir: &Path) -> NodeResult<Vec<String>> {
    Ok(inspect_local(env, dir)?
        .into_iter()
        .map(|r| format!("{} link={} out={} dir={} bin={} size={:?} mode={:?}", r.name, r.symlink, r.outside, r.dir, r.binary, r.size, r.mode))
        .collect())
}
