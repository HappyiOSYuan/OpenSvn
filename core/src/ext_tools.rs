// External compare / merge tools: find the installed ones, build their command lines, open a
// diff, run a three-way merge and wait for it. OpenSvn original code.
//
// Programs are started directly with one argument per item, never through a shell, so file names
// with spaces or quotes cannot change the command. Temp files live under the system temp directory
// in `opensvn-ext-<pid>/` and go away when the core exits.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

use serde::{Deserialize, Serialize};

use crate::svn::error::CommandError;

// ---- settings -------------------------------------------------------------------------

fn default_diff_tool() -> String {
    "none".into()
}

fn default_merge_tool() -> String {
    "same".into()
}

/// Which tool compares and which resolves conflicts. `diff_tool`: `none`, a tool id or `custom`.
/// `merge_tool`: `same` (the compare tool), `none`, a tool id or `custom`.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct ExtToolsSettings {
    #[serde(default = "default_diff_tool")]
    pub diff_tool: String,
    #[serde(default = "default_merge_tool")]
    pub merge_tool: String,
    /// The compare command when `diff_tool` is `custom`.
    #[serde(default)]
    pub custom_diff: String,
    /// The conflict command when `merge_tool` (or `diff_tool` through `same`) is `custom`; may be empty.
    #[serde(default)]
    pub custom_merge: String,
}

impl Default for ExtToolsSettings {
    fn default() -> Self {
        ExtToolsSettings {
            diff_tool: default_diff_tool(),
            merge_tool: default_merge_tool(),
            custom_diff: String::new(),
            custom_merge: String::new(),
        }
    }
}

impl ExtToolsSettings {
    /// The tool that resolves conflicts: `merge_tool`, or the compare tool for `same`.
    pub fn effective_merge_tool(&self) -> &str {
        if self.merge_tool == "same" {
            &self.diff_tool
        } else {
            &self.merge_tool
        }
    }
}

/// A settings patch value for `ext_tools` merged into `current`; every key is optional.
pub fn apply_patch(current: &ExtToolsSettings, patch: &serde_json::Value) -> Result<ExtToolsSettings, String> {
    let Some(map) = patch.as_object() else { return Err(tr!("ext_tools 必须是对象")) };
    let mut next = current.clone();
    let text = |key: &str| -> Result<Option<String>, String> {
        match map.get(key) {
            None => Ok(None),
            Some(serde_json::Value::String(s)) => Ok(Some(s.trim().to_string())),
            Some(_) => Err(tr!("ext_tools.{key} 必须是字符串", key)),
        }
    };
    let known = |id: &str, allow_same: bool| {
        id == "none" || id == "custom" || (allow_same && id == "same") || TOOLS.iter().any(|t| t.id == id)
    };
    if let Some(v) = text("diff_tool")? {
        if !known(&v, false) {
            return Err(tr!("不认识的比较工具：{name}", name = v));
        }
        next.diff_tool = v;
    }
    if let Some(v) = text("merge_tool")? {
        if !known(&v, true) {
            return Err(tr!("不认识的解决冲突工具：{name}", name = v));
        }
        next.merge_tool = v;
    }
    if let Some(v) = text("custom_diff")? {
        next.custom_diff = v;
    }
    if let Some(v) = text("custom_merge")? {
        next.custom_merge = v;
    }
    if next.diff_tool == "custom" {
        validate_custom(&next.custom_diff, Kind::Diff).map_err(|e| e.message)?;
    }
    if next.effective_merge_tool() == "custom" && !next.custom_merge.is_empty() {
        validate_custom(&next.custom_merge, Kind::Merge).map_err(|e| e.message)?;
    }
    Ok(next)
}

// ---- the tools --------------------------------------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Platform {
    Macos,
    Windows,
    Linux,
}

impl Platform {
    pub fn current() -> Self {
        if cfg!(target_os = "macos") {
            Platform::Macos
        } else if cfg!(windows) {
            Platform::Windows
        } else {
            Platform::Linux
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Diff,
    Merge,
}

struct ToolDef {
    id: &'static str,
    name: &'static str,
    platforms: &'static [Platform],
    diff: &'static [&'static str],
    merge: Option<&'static [&'static str]>,
    /// The program returns at once and the window lives on; waiting means reading its output pipe
    /// to the end (the window keeps it open), as git's mergetool does for opendiff.
    wait_by_pipe: bool,
}

use Platform::{Linux as L, Macos as M, Windows as W};

const TOOLS: &[ToolDef] = &[
    ToolDef {
        id: "kaleidoscope",
        name: "Kaleidoscope",
        platforms: &[M],
        diff: &["--label", "$LEFT_TITLE", "--label", "$RIGHT_TITLE", "$LEFT", "$RIGHT"],
        merge: Some(&["--merge", "--output", "$MERGED", "--base", "$BASE", "$MINE", "$THEIRS"]),
        wait_by_pipe: false,
    },
    ToolDef {
        id: "filemerge",
        name: "FileMerge",
        platforms: &[M],
        diff: &["$LEFT", "$RIGHT"],
        merge: Some(&["$MINE", "$THEIRS", "-ancestor", "$BASE", "-merge", "$MERGED"]),
        wait_by_pipe: true,
    },
    ToolDef {
        id: "vscode",
        name: "Visual Studio Code",
        platforms: &[M, W, L],
        diff: &["--wait", "--diff", "$LEFT", "$RIGHT"],
        merge: Some(&["--wait", "--merge", "$MINE", "$THEIRS", "$BASE", "$MERGED"]),
        wait_by_pipe: false,
    },
    ToolDef {
        id: "bbedit",
        name: "BBEdit",
        platforms: &[M],
        diff: &["--wait", "$LEFT", "$RIGHT"],
        merge: None,
        wait_by_pipe: false,
    },
    ToolDef {
        id: "beyond_compare",
        name: "Beyond Compare",
        platforms: &[M, W],
        diff: &["$LEFT", "$RIGHT"],
        merge: Some(&["$MINE", "$THEIRS", "$BASE", "$MERGED"]),
        wait_by_pipe: false,
    },
    ToolDef {
        id: "p4merge",
        name: "P4Merge",
        platforms: &[M, W],
        diff: &["$LEFT", "$RIGHT"],
        merge: Some(&["$BASE", "$THEIRS", "$MINE", "$MERGED"]),
        wait_by_pipe: false,
    },
    ToolDef {
        id: "winmerge",
        name: "WinMerge",
        platforms: &[W],
        diff: &["/e", "/u", "/dl", "$LEFT_TITLE", "/dr", "$RIGHT_TITLE", "$LEFT", "$RIGHT"],
        merge: Some(&["/e", "/u", "/o", "$MERGED", "$MINE", "$BASE", "$THEIRS"]),
        wait_by_pipe: false,
    },
    ToolDef {
        id: "tortoisemerge",
        name: "TortoiseMerge",
        platforms: &[W],
        diff: &["/base:$LEFT", "/mine:$RIGHT"],
        merge: Some(&["/base:$BASE", "/mine:$MINE", "/theirs:$THEIRS", "/merged:$MERGED"]),
        wait_by_pipe: false,
    },
];

fn tool_def(id: &str) -> Option<&'static ToolDef> {
    TOOLS.iter().find(|t| t.id == id)
}

/// What detection needs to know about the machine (tests give a fake).
pub trait Probe {
    fn exists(&self, path: &Path) -> bool;
    fn env(&self, name: &str) -> Option<String>;
    /// The developer directory `xcode-select -p` prints, when it prints one.
    fn developer_dir(&self) -> Option<PathBuf>;
}

pub struct RealProbe;

impl Probe for RealProbe {
    fn exists(&self, path: &Path) -> bool {
        path.exists()
    }

    fn env(&self, name: &str) -> Option<String> {
        std::env::var(name).ok().filter(|v| !v.is_empty())
    }

    fn developer_dir(&self) -> Option<PathBuf> {
        let out = std::process::Command::new("/usr/bin/xcode-select").arg("-p").output().ok()?;
        if !out.status.success() {
            return None;
        }
        let dir = String::from_utf8_lossy(&out.stdout).trim().to_string();
        (!dir.is_empty()).then(|| PathBuf::from(dir))
    }
}

/// The program files a tool may be at, best first. Only existence is checked, nothing is run.
fn program_candidates(id: &str, platform: Platform, probe: &dyn Probe) -> Vec<PathBuf> {
    let p = |s: &str| PathBuf::from(s);
    match platform {
        Platform::Macos => {
            let bins = |name: &str| vec![p(&format!("/usr/local/bin/{name}")), p(&format!("/opt/homebrew/bin/{name}"))];
            match id {
                "kaleidoscope" => bins("ksdiff"),
                // `/usr/bin/opendiff` exists on every Mac (a stub that offers to install the command line
                // tools); it only counts when the developer directory really holds FileMerge.
                "filemerge" => {
                    let dir = probe.developer_dir();
                    let has_app = dir.is_some_and(|d| probe.exists(&d.join("Applications/FileMerge.app")))
                        || probe.exists(Path::new("/Applications/Xcode.app/Contents/Applications/FileMerge.app"));
                    if has_app { vec![p("/usr/bin/opendiff")] } else { Vec::new() }
                }
                "vscode" => {
                    let mut v = bins("code");
                    v.push(p("/Applications/Visual Studio Code.app/Contents/Resources/app/bin/code"));
                    v
                }
                "bbedit" => bins("bbdiff"),
                "beyond_compare" => {
                    let mut v = bins("bcomp");
                    v.push(p("/Applications/Beyond Compare.app/Contents/MacOS/bcomp"));
                    v
                }
                "p4merge" => {
                    let mut v = bins("p4merge");
                    v.push(p("/Applications/p4merge.app/Contents/MacOS/p4merge"));
                    v.push(p("/Applications/P4Merge.app/Contents/MacOS/p4merge"));
                    v
                }
                _ => Vec::new(),
            }
        }
        Platform::Windows => {
            let mut roots: Vec<PathBuf> = ["ProgramFiles", "ProgramFiles(x86)", "ProgramW6432"]
                .iter()
                .filter_map(|k| probe.env(k))
                .map(PathBuf::from)
                .collect();
            roots.dedup();
            let under = |rel: &str| roots.iter().map(|r| r.join(rel)).collect::<Vec<_>>();
            let local = probe.env("LOCALAPPDATA").map(PathBuf::from);
            let in_local = |rel: &str| local.iter().map(|l| l.join(rel)).collect::<Vec<_>>();
            match id {
                "vscode" => {
                    let mut v = in_local("Programs/Microsoft VS Code/Code.exe");
                    v.extend(under("Microsoft VS Code/Code.exe"));
                    v
                }
                // BComp.exe waits for the window; BCompare.exe returns at once.
                "beyond_compare" => ["Beyond Compare 5", "Beyond Compare 4", "Beyond Compare 3"]
                    .iter()
                    .flat_map(|d| under(&format!("{d}/BComp.exe")))
                    .collect(),
                "p4merge" => under("Perforce/p4merge.exe"),
                "winmerge" => {
                    let mut v = under("WinMerge/WinMergeU.exe");
                    v.extend(in_local("Programs/WinMerge/WinMergeU.exe"));
                    v
                }
                "tortoisemerge" => under("TortoiseSVN/bin/TortoiseMerge.exe"),
                _ => Vec::new(),
            }
        }
        Platform::Linux => match id {
            "vscode" => vec![p("/usr/bin/code"), p("/usr/local/bin/code"), p("/snap/bin/code")],
            _ => Vec::new(),
        },
    }
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct ExtTool {
    pub id: String,
    pub name: String,
    pub found: bool,
    /// The program that was found.
    pub path: Option<String>,
    pub can_diff: bool,
    pub can_merge: bool,
    /// The compare command as it is run, with the variables (for showing).
    pub diff_command: String,
    pub merge_command: Option<String>,
    /// A note that explains where it comes from (`FileMerge` ships with Xcode).
    pub note: Option<String>,
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct ExtToolsReport {
    pub platform: Platform,
    /// Every tool supported on this platform, found or not (so the user sees what could be installed).
    pub tools: Vec<ExtTool>,
}

fn show_template(program: &str, tokens: &[&str]) -> String {
    let mut parts = vec![program.to_string()];
    parts.extend(tokens.iter().map(|t| if t.contains('$') { format!("\"{t}\"") } else { (*t).to_string() }));
    parts.join(" ")
}

/// The program's file name: the one found, or the usual one when the tool is not installed.
fn program_name(path: Option<&Path>, def: &ToolDef) -> String {
    let usual = match def.id {
        "kaleidoscope" => "ksdiff",
        "filemerge" => "opendiff",
        "vscode" => "code",
        "bbedit" => "bbdiff",
        "beyond_compare" => "bcomp",
        "winmerge" => "WinMergeU.exe",
        "tortoisemerge" => "TortoiseMerge.exe",
        other => other,
    };
    path.and_then(|p| p.file_name()).and_then(|n| n.to_str()).map(str::to_string).unwrap_or_else(|| usual.to_string())
}

pub fn detect_with(platform: Platform, probe: &dyn Probe) -> ExtToolsReport {
    let tools = TOOLS
        .iter()
        .filter(|t| t.platforms.contains(&platform))
        .map(|def| {
            let found = program_candidates(def.id, platform, probe).into_iter().find(|p| probe.exists(p));
            let name = program_name(found.as_deref(), def);
            ExtTool {
                id: def.id.to_string(),
                name: def.name.to_string(),
                found: found.is_some(),
                note: (def.id == "filemerge").then(|| tr!("随 Xcode 安装")),
                can_diff: true,
                can_merge: def.merge.is_some(),
                diff_command: show_template(&name, def.diff),
                merge_command: def.merge.map(|m| show_template(&name, m)),
                path: found.map(|p| p.to_string_lossy().into_owned()),
            }
        })
        .collect();
    ExtToolsReport { platform, tools }
}

pub fn detect() -> ExtToolsReport {
    detect_with(Platform::current(), &RealProbe)
}

// ---- command lines ----------------------------------------------------------------------

/// The values of the variables a command may use.
#[derive(Debug, Clone, Default)]
pub struct Vars {
    pub left: String,
    pub right: String,
    pub left_title: String,
    pub right_title: String,
    pub base: String,
    pub mine: String,
    pub theirs: String,
    pub merged: String,
}

const DIFF_VARS: [&str; 4] = ["LEFT", "RIGHT", "LEFT_TITLE", "RIGHT_TITLE"];
const MERGE_VARS: [&str; 8] = ["LEFT", "RIGHT", "LEFT_TITLE", "RIGHT_TITLE", "BASE", "MINE", "THEIRS", "MERGED"];

fn value_of<'a>(vars: &'a Vars, name: &str) -> Option<&'a str> {
    Some(match name {
        "LEFT" => &vars.left,
        "RIGHT" => &vars.right,
        "LEFT_TITLE" => &vars.left_title,
        "RIGHT_TITLE" => &vars.right_title,
        "BASE" => &vars.base,
        "MINE" => &vars.mine,
        "THEIRS" => &vars.theirs,
        "MERGED" => &vars.merged,
        _ => return None,
    })
}

/// The variable names (`$NAME`, upper-case letters and `_`) written in `text`, in order.
fn variables_in(text: &str) -> Vec<String> {
    let mut out = Vec::new();
    let bytes = text.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'$' {
            let start = i + 1;
            let mut end = start;
            while end < bytes.len() && (bytes[end].is_ascii_uppercase() || bytes[end] == b'_') {
                end += 1;
            }
            if end > start {
                out.push(text[start..end].to_string());
            }
            i = end.max(i + 1);
        } else {
            i += 1;
        }
    }
    out
}

/// Replace `$NAME` in one argument. Values are put in as they are: they are never split again.
fn expand(token: &str, vars: &Vars) -> String {
    let mut out = String::new();
    let mut rest = token;
    while let Some(at) = rest.find('$') {
        out.push_str(&rest[..at]);
        let after = &rest[at + 1..];
        let len = after.bytes().take_while(|b| b.is_ascii_uppercase() || *b == b'_').count();
        // The longest known name that is a prefix (LEFT_TITLE before LEFT).
        let name = (1..=len).rev().map(|n| &after[..n]).find(|n| value_of(vars, n).is_some());
        match name {
            Some(name) => {
                out.push_str(value_of(vars, name).unwrap_or(""));
                rest = &after[name.len()..];
            }
            None => {
                out.push('$');
                rest = after;
            }
        }
    }
    out.push_str(rest);
    out
}

/// Split a command line the way a person writes it: spaces separate, `"..."` and `'...'` group
/// (a backslash only escapes a double quote inside double quotes, so Windows paths survive).
pub fn split_command(line: &str) -> Result<Vec<String>, String> {
    let mut out: Vec<String> = Vec::new();
    let mut cur = String::new();
    let mut started = false;
    let mut quote: Option<char> = None;
    let mut chars = line.chars().peekable();
    while let Some(c) = chars.next() {
        match (quote, c) {
            (Some(q), c) if c == q => quote = None,
            (Some('"'), '\\') if chars.peek() == Some(&'"') => {
                cur.push('"');
                chars.next();
            }
            (Some(_), c) => cur.push(c),
            (None, '"' | '\'') => {
                quote = Some(c);
                started = true;
            }
            (None, c) if c.is_whitespace() => {
                if started {
                    out.push(std::mem::take(&mut cur));
                    started = false;
                }
            }
            (None, c) => {
                cur.push(c);
                started = true;
            }
        }
    }
    if quote.is_some() {
        return Err(tr!("命令里的引号没有配对"));
    }
    if started {
        out.push(cur);
    }
    Ok(out)
}

fn invalid(message: impl Into<String>) -> CommandError {
    CommandError::with_kind(crate::svn::error::ErrorKind::InvalidValue, message)
}

/// Check a custom command. A compare command needs `$LEFT` and `$RIGHT`; a conflict command needs
/// `$MINE`, `$THEIRS` and `$MERGED` (the result has to be written somewhere). Unknown `$NAME`s are refused.
pub fn validate_custom(command: &str, kind: Kind) -> Result<(), CommandError> {
    let tokens = split_command(command).map_err(invalid)?;
    if tokens.is_empty() {
        return Err(invalid(if kind == Kind::Diff { tr!("比较命令是空的") } else { tr!("解决冲突命令是空的") }));
    }
    if !variables_in(&tokens[0]).is_empty() {
        return Err(invalid(tr!("命令的第一项是要运行的程序，不能用变量")));
    }
    let allowed: &[&str] = if kind == Kind::Diff { &DIFF_VARS } else { &MERGE_VARS };
    let used: Vec<String> = tokens.iter().flat_map(|t| variables_in(t)).collect();
    if let Some(unknown) = used.iter().find(|v| !allowed.contains(&v.as_str())) {
        return Err(invalid(tr!("不认识的变量 ${name}，可以用：{allowed}", name = unknown, allowed = allowed.iter().map(|v| format!("${v}")).collect::<Vec<_>>().join(" "))));
    }
    let need: &[&str] = if kind == Kind::Diff { &["LEFT", "RIGHT"] } else { &["MINE", "THEIRS", "MERGED"] };
    if need.iter().any(|n| !used.iter().any(|u| u == n)) {
        let names = need.iter().map(|n| format!("${n}")).collect::<Vec<_>>().join(&tr!(" 和 "));
        return Err(invalid(if kind == Kind::Diff { tr!("比较命令里要有 {names}", names) } else { tr!("解决冲突命令里要有 {names}", names) }));
    }
    Ok(())
}

/// A command ready to start.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Launch {
    pub program: String,
    pub args: Vec<String>,
    pub tool_name: String,
    pub wait_by_pipe: bool,
}

/// The command line of a built-in tool.
pub fn build_tool_command(id: &str, program: &str, kind: Kind, vars: &Vars) -> Result<Launch, CommandError> {
    let def = tool_def(id).ok_or_else(|| invalid(tr!("不认识的工具：{name}", name = id)))?;
    let template = match kind {
        Kind::Diff => def.diff,
        Kind::Merge => def.merge.ok_or_else(|| invalid(tr!("{name} 不支持三方合并", name = def.name)))?,
    };
    Ok(Launch {
        program: program.to_string(),
        args: template.iter().map(|t| expand(t, vars)).collect(),
        tool_name: def.name.to_string(),
        wait_by_pipe: def.wait_by_pipe,
    })
}

/// The command line of a custom command.
pub fn build_custom_command(command: &str, kind: Kind, vars: &Vars) -> Result<Launch, CommandError> {
    validate_custom(command, kind)?;
    let tokens = split_command(command).map_err(invalid)?;
    Ok(Launch {
        program: tokens[0].clone(),
        args: tokens[1..].iter().map(|t| expand(t, vars)).collect(),
        tool_name: tr!("自定义命令"),
        wait_by_pipe: false,
    })
}

/// Which program and command to use: the settings' choice or `tool_override` (a tool id or `custom`).
pub fn resolve_launch(
    settings: &ExtToolsSettings,
    kind: Kind,
    tool_override: Option<&str>,
    report: &ExtToolsReport,
    vars: &Vars,
) -> Result<Launch, CommandError> {
    let chosen = match (tool_override, kind) {
        (Some(t), _) => t,
        (None, Kind::Diff) => settings.diff_tool.as_str(),
        (None, Kind::Merge) => settings.effective_merge_tool(),
    };
    match chosen {
        "none" | "" => Err(CommandError::tool_not_found(match kind {
            Kind::Diff => tr!("还没有选外部比较工具"),
            Kind::Merge => tr!("还没有选解决冲突用的工具"),
        })),
        "custom" => {
            let command = if kind == Kind::Diff { &settings.custom_diff } else { &settings.custom_merge };
            if command.trim().is_empty() {
                return Err(CommandError::tool_not_found(tr!("自定义命令是空的")));
            }
            build_custom_command(command, kind, vars)
        }
        id => {
            let def = tool_def(id).ok_or_else(|| invalid(tr!("不认识的工具：{name}", name = id)))?;
            let tool = report.tools.iter().find(|t| t.id == id);
            let Some(path) = tool.and_then(|t| t.path.as_deref()) else {
                return Err(CommandError::tool_not_found(tr!("没有找到 {name}，可能已经卸载", name = def.name)));
            };
            build_tool_command(id, path, kind, vars)
        }
    }
}

// ---- temp files ---------------------------------------------------------------------------

static TEMP_SEQ: AtomicU64 = AtomicU64::new(0);

fn temp_root() -> PathBuf {
    std::env::temp_dir().join(format!("opensvn-ext-{}", std::process::id()))
}

/// A fresh empty directory for the files of one launch.
pub fn new_temp_dir() -> Result<PathBuf, CommandError> {
    let dir = temp_root().join(TEMP_SEQ.fetch_add(1, Ordering::SeqCst).to_string());
    std::fs::create_dir_all(&dir).map_err(|e| CommandError::other(tr!("无法创建临时目录：{error}", error = e)))?;
    Ok(dir)
}

/// Write `content` as a read-only file `name` in `dir`.
pub fn write_readonly(dir: &Path, name: &str, content: &[u8]) -> Result<PathBuf, CommandError> {
    let file = dir.join(name);
    std::fs::write(&file, content).map_err(|e| CommandError::other(tr!("无法写入临时文件：{error}", error = e)))?;
    if let Ok(meta) = std::fs::metadata(&file) {
        let mut perm = meta.permissions();
        perm.set_readonly(true);
        let _ = std::fs::set_permissions(&file, perm);
    }
    Ok(file)
}

/// `Name (r12).java`: the revision goes before the extension so that the tool still colours the code.
pub fn titled_name(path: &str, label: &str) -> String {
    let name = path.rsplit('/').next().unwrap_or(path);
    match name.rsplit_once('.') {
        Some((stem, ext)) if !stem.is_empty() => format!("{stem} ({label}).{ext}"),
        _ => format!("{name} ({label})"),
    }
}

/// Delete this process's temp files (called when the core exits) and the leftovers of cores that died
/// more than a day ago.
pub fn cleanup_temp() {
    let _ = std::fs::remove_dir_all(temp_root());
}

pub fn sweep_old_temp() {
    let Ok(rd) = std::fs::read_dir(std::env::temp_dir()) else { return };
    let own = temp_root();
    for entry in rd.flatten() {
        let path = entry.path();
        let name = entry.file_name().to_string_lossy().into_owned();
        let ours = name.strip_prefix("opensvn-ext-").is_some_and(|n| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()));
        let old = entry
            .metadata()
            .and_then(|m| m.modified())
            .ok()
            .and_then(|t| t.elapsed().ok())
            .is_some_and(|age| age.as_secs() > 24 * 3600);
        if ours && old && path != own {
            let _ = std::fs::remove_dir_all(&path);
        }
    }
}

// ---- starting programs ----------------------------------------------------------------------

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct Opened {
    pub tool: String,
    /// The program that was started.
    pub program: String,
    pub left: Option<String>,
    pub right: Option<String>,
}

fn start_failed(launch: &Launch, error: &std::io::Error) -> CommandError {
    if error.kind() == std::io::ErrorKind::NotFound || error.kind() == std::io::ErrorKind::PermissionDenied {
        CommandError::tool_not_found(tr!("没能打开 {name}：{program} 不在了，可能已经卸载", name = launch.tool_name, program = launch.program))
    } else {
        CommandError::other(tr!("没能打开 {name}：{error}", name = launch.tool_name, error))
    }
}

/// Start `launch` and return without waiting for the window. A program that fails to start, or
/// exits at once with an error, is reported; one that keeps running is left alone (a thread collects
/// its exit so it leaves no zombie).
pub fn spawn_detached(launch: &Launch) -> Result<(), CommandError> {
    let mut child = std::process::Command::new(&launch.program)
        .args(&launch.args)
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .spawn()
        .map_err(|e| start_failed(launch, &e))?;
    let deadline = std::time::Instant::now() + std::time::Duration::from_millis(600);
    loop {
        match child.try_wait() {
            Ok(Some(status)) if !status.success() => {
                return Err(CommandError::other(tr!(
                    "没能打开 {name}：程序马上退出了（退出码 {code}）",
                    name = launch.tool_name,
                    code = status.code().map(|c| c.to_string()).unwrap_or_else(|| tr!("未知"))
                )));
            }
            Ok(Some(_)) => return Ok(()),
            Ok(None) if std::time::Instant::now() < deadline => std::thread::sleep(std::time::Duration::from_millis(30)),
            _ => break,
        }
    }
    std::thread::spawn(move || {
        let _ = child.wait();
    });
    Ok(())
}

/// Start `launch` and wait until it is over. Returns the exit code (None when a signal ended it).
pub fn run_and_wait(launch: &Launch) -> Result<Option<i32>, CommandError> {
    use std::io::Read;
    let mut command = std::process::Command::new(&launch.program);
    command.args(&launch.args).stdin(std::process::Stdio::null()).stderr(std::process::Stdio::null());
    command.stdout(if launch.wait_by_pipe { std::process::Stdio::piped() } else { std::process::Stdio::null() });
    let mut child = command.spawn().map_err(|e| start_failed(launch, &e))?;
    if let (true, Some(mut pipe)) = (launch.wait_by_pipe, child.stdout.take()) {
        // The program returns at once, its window keeps the pipe open until it is closed.
        let mut sink = Vec::new();
        let _ = pipe.read_to_end(&mut sink);
    }
    let status = child.wait().map_err(|e| CommandError::other(tr!("等不到 {name} 结束：{error}", name = launch.tool_name, error = e)))?;
    Ok(status.code())
}

/// The 1-based lines that start a conflict (`<<<<<<<`) in `text`.
pub fn conflict_marker_lines(text: &str) -> Vec<u32> {
    text.lines()
        .enumerate()
        .filter(|(_, l)| l.starts_with("<<<<<<<") && (l.len() == 7 || l.as_bytes().get(7) == Some(&b' ')))
        .map(|(i, _)| i as u32 + 1)
        .collect()
}

/// The three files svn left for a text conflict: (base, mine, theirs), relative to the working copy.
/// `helpers` are the file names `svn status` lists for the item (`conflict_files`).
pub fn classify_conflict_files(file: &str, helpers: &[String]) -> Option<(String, String, String)> {
    let name = file.rsplit('/').next().unwrap_or(file);
    let dir = file.strip_suffix(name).unwrap_or("");
    let mut mine: Option<String> = None;
    let mut revs: Vec<(u64, String)> = Vec::new();
    let mut left: Option<String> = None;
    let mut right: Option<String> = None;
    for helper in helpers {
        let h = helper.replace('\\', "/");
        let base = h.rsplit('/').next().unwrap_or(&h);
        let Some(rest) = base.strip_prefix(name).and_then(|r| r.strip_prefix('.')) else { continue };
        let rev_of = |s: &str| s.strip_prefix('r').and_then(|n| n.parse::<u64>().ok());
        if rest == "mine" || rest == "working" {
            mine = Some(format!("{dir}{base}"));
        } else if let Some(n) = rest.strip_prefix("merge-left.").and_then(rev_of) {
            let _ = n;
            left = Some(format!("{dir}{base}"));
        } else if let Some(n) = rest.strip_prefix("merge-right.").and_then(rev_of) {
            let _ = n;
            right = Some(format!("{dir}{base}"));
        } else if let Some(n) = rev_of(rest) {
            revs.push((n, format!("{dir}{base}")));
        }
    }
    revs.sort();
    let (base, theirs) = match (left, right, revs.as_slice()) {
        (Some(l), Some(r), _) => (l, r),
        (_, _, [first, .., last]) => (first.1.clone(), last.1.clone()),
        _ => return None,
    };
    Some((base, mine?, theirs))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeSet;

    struct Fake {
        files: BTreeSet<String>,
        env: Vec<(&'static str, &'static str)>,
        dev: Option<&'static str>,
    }

    impl Probe for Fake {
        fn exists(&self, path: &Path) -> bool {
            self.files.contains(&path.to_string_lossy().replace('\\', "/"))
        }

        fn env(&self, name: &str) -> Option<String> {
            self.env.iter().find(|(k, _)| *k == name).map(|(_, v)| v.to_string())
        }

        fn developer_dir(&self) -> Option<PathBuf> {
            self.dev.map(PathBuf::from)
        }
    }

    fn fake(files: &[&str], dev: Option<&'static str>) -> Fake {
        Fake { files: files.iter().map(|s| s.to_string()).collect(), env: Vec::new(), dev }
    }

    fn vars() -> Vars {
        Vars {
            left: "/t/Left (r1).txt".into(),
            right: "/w/My File.txt".into(),
            left_title: "Left r1".into(),
            right_title: "Working copy".into(),
            base: "/w/f.r1".into(),
            mine: "/w/f.mine".into(),
            theirs: "/w/f.r2".into(),
            merged: "/w/f".into(),
        }
    }

    fn command(id: &str, kind: Kind) -> Vec<String> {
        let launch = build_tool_command(id, "/bin/tool", kind, &vars()).unwrap();
        assert_eq!(launch.program, "/bin/tool");
        launch.args
    }

    #[test]
    fn every_tools_command_line() {
        assert_eq!(
            command("kaleidoscope", Kind::Diff),
            ["--label", "Left r1", "--label", "Working copy", "/t/Left (r1).txt", "/w/My File.txt"]
        );
        assert_eq!(
            command("kaleidoscope", Kind::Merge),
            ["--merge", "--output", "/w/f", "--base", "/w/f.r1", "/w/f.mine", "/w/f.r2"]
        );
        assert_eq!(command("filemerge", Kind::Diff), ["/t/Left (r1).txt", "/w/My File.txt"]);
        assert_eq!(
            command("filemerge", Kind::Merge),
            ["/w/f.mine", "/w/f.r2", "-ancestor", "/w/f.r1", "-merge", "/w/f"]
        );
        assert_eq!(command("vscode", Kind::Diff), ["--wait", "--diff", "/t/Left (r1).txt", "/w/My File.txt"]);
        assert_eq!(command("vscode", Kind::Merge), ["--wait", "--merge", "/w/f.mine", "/w/f.r2", "/w/f.r1", "/w/f"]);
        assert_eq!(command("bbedit", Kind::Diff), ["--wait", "/t/Left (r1).txt", "/w/My File.txt"]);
        assert_eq!(command("beyond_compare", Kind::Diff), ["/t/Left (r1).txt", "/w/My File.txt"]);
        assert_eq!(command("beyond_compare", Kind::Merge), ["/w/f.mine", "/w/f.r2", "/w/f.r1", "/w/f"]);
        assert_eq!(command("p4merge", Kind::Merge), ["/w/f.r1", "/w/f.r2", "/w/f.mine", "/w/f"]);
        assert_eq!(
            command("winmerge", Kind::Diff),
            ["/e", "/u", "/dl", "Left r1", "/dr", "Working copy", "/t/Left (r1).txt", "/w/My File.txt"]
        );
        assert_eq!(command("winmerge", Kind::Merge), ["/e", "/u", "/o", "/w/f", "/w/f.mine", "/w/f.r1", "/w/f.r2"]);
        assert_eq!(command("tortoisemerge", Kind::Diff), ["/base:/t/Left (r1).txt", "/mine:/w/My File.txt"]);
        assert_eq!(
            command("tortoisemerge", Kind::Merge),
            ["/base:/w/f.r1", "/mine:/w/f.mine", "/theirs:/w/f.r2", "/merged:/w/f"]
        );
    }

    #[test]
    fn bbedit_cannot_merge_and_unknown_tools_are_refused() {
        let error = build_tool_command("bbedit", "/x", Kind::Merge, &vars()).unwrap_err();
        assert!(error.message.contains("BBEdit"));
        assert!(build_tool_command("nope", "/x", Kind::Diff, &vars()).is_err());
        assert!(build_tool_command("filemerge", "/usr/bin/opendiff", Kind::Merge, &vars()).unwrap().wait_by_pipe);
        assert!(!build_tool_command("vscode", "/x", Kind::Merge, &vars()).unwrap().wait_by_pipe);
    }

    #[test]
    fn values_with_spaces_and_dollars_stay_one_argument() {
        let mut v = vars();
        v.left = "/a b/$RIGHT \"q\".txt".into();
        let launch = build_custom_command("tool --a \"$LEFT\" $RIGHT", Kind::Diff, &v).unwrap();
        assert_eq!(launch.program, "tool");
        assert_eq!(launch.args, ["--a", "/a b/$RIGHT \"q\".txt", "/w/My File.txt"]);
    }

    #[test]
    fn longer_variable_names_win() {
        let launch = build_custom_command("t $LEFT_TITLE/$LEFT $RIGHT", Kind::Diff, &vars()).unwrap();
        assert_eq!(launch.args[0], "Left r1//t/Left (r1).txt");
    }

    #[test]
    fn custom_command_validation() {
        assert!(validate_custom("difftool $LEFT $RIGHT", Kind::Diff).is_ok());
        assert!(validate_custom("difftool \"$LEFT\" \"$RIGHT\" --title \"$LEFT_TITLE\"", Kind::Diff).is_ok());
        assert_eq!(validate_custom("difftool $LEFT", Kind::Diff).unwrap_err().message, "比较命令里要有 $LEFT 和 $RIGHT");
        assert!(validate_custom("   ", Kind::Diff).is_err());
        assert!(validate_custom("difftool \"$LEFT $RIGHT", Kind::Diff).unwrap_err().message.contains("引号"));
        assert!(validate_custom("difftool $LEFT $RIGHT $MINE", Kind::Diff).unwrap_err().message.contains("$MINE"));
        assert!(validate_custom("$LEFT $RIGHT", Kind::Diff).is_err());
        assert!(validate_custom("mergetool \"$BASE\" \"$MINE\" \"$THEIRS\" -o \"$MERGED\"", Kind::Merge).is_ok());
        assert!(validate_custom("mergetool $MINE $THEIRS", Kind::Merge).unwrap_err().message.contains("$MERGED"));
        let error = validate_custom("x $LEFT $RIGHT", Kind::Merge).unwrap_err();
        assert_eq!(serde_json::to_value(&error).unwrap()["kind"], "invalid_value");
    }

    #[test]
    fn splitting_keeps_windows_paths_and_quotes() {
        assert_eq!(
            split_command(r#""C:\Program Files\Tool\t.exe" /a "x y" 'z w' plain"#).unwrap(),
            [r"C:\Program Files\Tool\t.exe", "/a", "x y", "z w", "plain"]
        );
        assert_eq!(split_command(r#"a "b \" c" d"#).unwrap(), ["a", "b \" c", "d"]);
        assert_eq!(split_command(r#"a "" b"#).unwrap(), ["a", "", "b"]);
    }

    #[test]
    fn macos_detection_looks_at_files_only() {
        let probe = fake(
            &[
                "/usr/local/bin/ksdiff",
                "/Applications/Visual Studio Code.app/Contents/Resources/app/bin/code",
                "/Applications/Beyond Compare.app/Contents/MacOS/bcomp",
                "/usr/bin/opendiff",
            ],
            Some("/Library/Developer/CommandLineTools"),
        );
        let report = detect_with(Platform::Macos, &probe);
        let get = |id: &str| report.tools.iter().find(|t| t.id == id).unwrap();
        assert!(get("kaleidoscope").found);
        assert_eq!(get("kaleidoscope").path.as_deref(), Some("/usr/local/bin/ksdiff"));
        assert_eq!(get("vscode").path.as_deref(), Some("/Applications/Visual Studio Code.app/Contents/Resources/app/bin/code"));
        assert!(get("beyond_compare").found);
        assert!(!get("p4merge").found && !get("bbedit").found);
        // The opendiff stub is there, but the command line tools hold no FileMerge.
        assert!(!get("filemerge").found);
        assert!(!report.tools.iter().any(|t| t.id == "winmerge" || t.id == "tortoisemerge"));
        assert!(!get("bbedit").can_merge && get("kaleidoscope").can_merge);
        assert_eq!(get("bbedit").diff_command, "bbdiff --wait \"$LEFT\" \"$RIGHT\"");
    }

    #[test]
    fn filemerge_needs_xcode() {
        let with_xcode = fake(
            &["/usr/bin/opendiff", "/Applications/Xcode.app/Contents/Developer/Applications/FileMerge.app"],
            Some("/Applications/Xcode.app/Contents/Developer"),
        );
        let report = detect_with(Platform::Macos, &with_xcode);
        let tool = report.tools.iter().find(|t| t.id == "filemerge").unwrap();
        assert!(tool.found && tool.can_merge);
        assert_eq!(tool.note.as_deref(), Some("随 Xcode 安装"));
        // `xcode-select -p` fails: no developer directory, no FileMerge.
        let none = fake(&["/usr/bin/opendiff"], None);
        assert!(!detect_with(Platform::Macos, &none).tools.iter().find(|t| t.id == "filemerge").unwrap().found);
    }

    #[test]
    fn windows_detection() {
        let mut probe = fake(
            &[
                "C:/Program Files/WinMerge/WinMergeU.exe",
                "C:/Users/u/AppData/Local/Programs/Microsoft VS Code/Code.exe",
                "C:/Program Files/Beyond Compare 4/BComp.exe",
            ],
            None,
        );
        probe.env = vec![("ProgramFiles", "C:/Program Files"), ("LOCALAPPDATA", "C:/Users/u/AppData/Local")];
        let report = detect_with(Platform::Windows, &probe);
        let get = |id: &str| report.tools.iter().find(|t| t.id == id).unwrap();
        assert!(get("winmerge").found && get("vscode").found && get("beyond_compare").found);
        assert!(!get("tortoisemerge").found && !get("p4merge").found);
        assert!(!report.tools.iter().any(|t| t.id == "kaleidoscope" || t.id == "filemerge"));
        assert_eq!(get("winmerge").diff_command, "WinMergeU.exe /e /u /dl \"$LEFT_TITLE\" /dr \"$RIGHT_TITLE\" \"$LEFT\" \"$RIGHT\"");
    }

    #[test]
    fn choosing_the_tool() {
        let probe = fake(&["/usr/local/bin/ksdiff", "/usr/local/bin/bbdiff"], None);
        let report = detect_with(Platform::Macos, &probe);
        let mut settings = ExtToolsSettings::default();
        let none = resolve_launch(&settings, Kind::Diff, None, &report, &vars()).unwrap_err();
        assert_eq!(serde_json::to_value(&none).unwrap()["kind"], "tool_not_found");
        settings.diff_tool = "kaleidoscope".into();
        let launch = resolve_launch(&settings, Kind::Diff, None, &report, &vars()).unwrap();
        assert_eq!(launch.program, "/usr/local/bin/ksdiff");
        // The conflict tool follows the compare tool.
        let merge = resolve_launch(&settings, Kind::Merge, None, &report, &vars()).unwrap();
        assert_eq!(merge.args[0], "--merge");
        // A tool that cannot merge, or is not installed, is refused with its own kind.
        settings.diff_tool = "bbedit".into();
        assert!(resolve_launch(&settings, Kind::Merge, None, &report, &vars()).is_err());
        let gone = resolve_launch(&settings, Kind::Diff, Some("p4merge"), &report, &vars()).unwrap_err();
        assert_eq!(serde_json::to_value(&gone).unwrap()["kind"], "tool_not_found");
        settings.diff_tool = "custom".into();
        settings.custom_diff = "mydiff $LEFT $RIGHT".into();
        assert_eq!(resolve_launch(&settings, Kind::Diff, None, &report, &vars()).unwrap().program, "mydiff");
        settings.custom_merge = String::new();
        assert!(resolve_launch(&settings, Kind::Merge, None, &report, &vars()).is_err());
    }

    #[test]
    fn settings_patch_is_checked() {
        let current = ExtToolsSettings::default();
        let next = apply_patch(&current, &serde_json::json!({"diff_tool": "vscode", "merge_tool": "same"})).unwrap();
        assert_eq!((next.diff_tool.as_str(), next.effective_merge_tool()), ("vscode", "vscode"));
        assert!(apply_patch(&current, &serde_json::json!({"diff_tool": "nope"})).is_err());
        assert!(apply_patch(&current, &serde_json::json!({"diff_tool": "same"})).is_err());
        assert!(apply_patch(&current, &serde_json::json!({"diff_tool": "custom", "custom_diff": "x $LEFT"})).is_err());
        let custom = apply_patch(&current, &serde_json::json!({"diff_tool": "custom", "custom_diff": "x $LEFT $RIGHT"})).unwrap();
        assert_eq!(custom.custom_diff, "x $LEFT $RIGHT");
        assert!(apply_patch(&current, &serde_json::json!(3)).is_err());
    }

    #[test]
    fn conflict_markers_and_helper_files() {
        assert_eq!(conflict_marker_lines("a\n<<<<<<< .mine\nx\n=======\ny\n>>>>>>> .r5\nb\n<<<<<<<\n"), [2, 8]);
        assert!(conflict_marker_lines("<<<<<<<<< not\n").is_empty());
        let helpers = ["dir/f.txt.r5".to_string(), "dir/f.txt.mine".to_string(), "dir/f.txt.r7".to_string()];
        assert_eq!(
            classify_conflict_files("dir/f.txt", &helpers),
            Some(("dir/f.txt.r5".into(), "dir/f.txt.mine".into(), "dir/f.txt.r7".into()))
        );
        let merge = ["f.working".to_string(), "f.merge-left.r2".to_string(), "f.merge-right.r9".to_string()];
        assert_eq!(classify_conflict_files("f", &merge), Some(("f.merge-left.r2".into(), "f.working".into(), "f.merge-right.r9".into())));
        assert_eq!(classify_conflict_files("f", &["f.mine".to_string()]), None);
    }

    #[test]
    fn temp_names_keep_the_extension() {
        assert_eq!(titled_name("src/A.java", "r4821"), "A (r4821).java");
        assert_eq!(titled_name("Makefile", "r1"), "Makefile (r1)");
        assert_eq!(titled_name(".env", "r1"), ".env (r1)");
    }

    #[cfg(unix)]
    #[test]
    fn programs_are_started_without_a_shell_and_waited_for() {
        use std::os::unix::fs::PermissionsExt;
        let dir = tempfile::tempdir().unwrap();
        // A "merge tool" that copies theirs to the result and records its arguments.
        let script = dir.path().join("fake tool.sh");
        std::fs::write(&script, "#!/bin/sh\ncp \"$2\" \"$3\"\nprintf '%s|' \"$@\" > \"$3.args\"\nexit 0\n").unwrap();
        std::fs::set_permissions(&script, std::fs::Permissions::from_mode(0o755)).unwrap();
        let theirs = dir.path().join("th eirs.txt");
        std::fs::write(&theirs, "theirs\n").unwrap();
        let merged = dir.path().join("merged $(touch hacked).txt");
        std::fs::write(&merged, "<<<<<<< mine\nx\n=======\ny\n>>>>>>> theirs\n").unwrap();
        let v = Vars {
            mine: "m".into(),
            theirs: theirs.to_string_lossy().into_owned(),
            merged: merged.to_string_lossy().into_owned(),
            ..Vars::default()
        };
        let command = format!("\"{}\" $MINE $THEIRS $MERGED", script.display());
        let launch = build_custom_command(&command, Kind::Merge, &v).unwrap();
        assert_eq!(run_and_wait(&launch).unwrap(), Some(0));
        assert_eq!(std::fs::read_to_string(&merged).unwrap(), "theirs\n");
        assert!(!dir.path().join("hacked").exists());
        let recorded = std::fs::read_to_string(format!("{}.args", merged.display())).unwrap();
        assert!(recorded.contains("th eirs.txt|"), "{recorded}");
        // Exit codes come back; a missing program is `tool_not_found`.
        let fail = Launch { program: "/bin/sh".into(), args: vec!["-c".into(), "exit 3".into()], tool_name: "t".into(), wait_by_pipe: false };
        assert_eq!(run_and_wait(&fail).unwrap(), Some(3));
        let gone = Launch { program: "/no/such/program".into(), args: vec![], tool_name: "Gone".into(), wait_by_pipe: false };
        assert_eq!(serde_json::to_value(run_and_wait(&gone).unwrap_err()).unwrap()["kind"], "tool_not_found");
        assert_eq!(serde_json::to_value(spawn_detached(&gone).unwrap_err()).unwrap()["kind"], "tool_not_found");
        // Detached: a program that exits with an error at once is reported, one that succeeds is not.
        assert!(spawn_detached(&Launch { program: "/bin/sh".into(), args: vec!["-c".into(), "exit 1".into()], tool_name: "t".into(), wait_by_pipe: false }).is_err());
        assert!(spawn_detached(&Launch { program: "/usr/bin/true".into(), args: vec![], tool_name: "t".into(), wait_by_pipe: false }).is_ok());
    }
}
