// Open a folder in a terminal. OpenSvn original code.
//
// Every argument is passed on its own (no shell string is built), so a folder name with spaces,
// quotes or `$` is safe. Which terminal: the setting `terminal_app`, else the platform default.

use std::path::Path;

use serde::Serialize;

use crate::svn::error::CommandError;

pub const KNOWN: [&str; 5] = ["terminal", "iterm", "windows_terminal", "powershell", "cmd"];

pub fn label(app: &str) -> String {
    match app {
        "terminal" => tr!("终端"),
        "iterm" => "iTerm".into(),
        "windows_terminal" => "Windows Terminal".into(),
        "powershell" => "PowerShell".into(),
        "cmd" => tr!("命令提示符"),
        _ => tr!("终端"),
    }
}

/// A program and its arguments, one by one, and the folder it starts in (None: the program gets the
/// folder as an argument).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Plan {
    pub app: String,
    pub program: String,
    pub args: Vec<String>,
    pub cwd: Option<String>,
}

/// The terminals of a platform (`macos`, `windows`), in the order they are offered.
pub fn known_for(platform: &str) -> &'static [&'static str] {
    match platform {
        "macos" => &["terminal", "iterm"],
        "windows" => &["windows_terminal", "powershell", "cmd"],
        _ => &[],
    }
}

/// The command that opens `dir` in `app`.
pub fn plan(app: &str, platform: &str, dir: &str) -> Result<Plan, CommandError> {
    let make = |program: &str, args: Vec<String>, cwd: Option<String>| Plan { app: app.to_string(), program: program.to_string(), args, cwd };
    match (platform, app) {
        ("macos", "terminal") => Ok(make("open", vec!["-a".into(), "Terminal".into(), dir.into()], None)),
        ("macos", "iterm") => Ok(make("open", vec!["-a".into(), "iTerm".into(), dir.into()], None)),
        ("windows", "windows_terminal") => Ok(make("wt", vec!["-d".into(), dir.into()], None)),
        ("windows", "powershell") => Ok(make(
            "powershell",
            vec!["-NoExit".into(), "-Command".into(), format!("Set-Location -LiteralPath '{}'", dir.replace('\'', "''"))],
            None,
        )),
        // `cmd /K cd /d "<dir>"` needs quoting that Windows argument passing cannot express safely:
        // cmd starts in the folder instead.
        ("windows", "cmd") => Ok(make("cmd", vec!["/K".into()], Some(dir.to_string()))),
        _ => Err(CommandError::tool_not_found(tr!("这个系统上没有 {name} 可用", name = label(app)))),
    }
}

/// Which of the platform's terminals exist. `exists` answers for an id; the default is the first
/// available one (macOS: Terminal; Windows: Windows Terminal, else PowerShell).
pub fn available_with(platform: &str, exists: &dyn Fn(&str) -> bool) -> Vec<&'static str> {
    known_for(platform).iter().copied().filter(|a| exists(a)).collect()
}

/// The terminal to use: the chosen one when it exists, `tool_not_found` (with the usable ones) when it
/// does not, the platform default when nothing was chosen.
pub fn choose(setting: Option<&str>, platform: &str, exists: &dyn Fn(&str) -> bool) -> Result<&'static str, CommandError> {
    let available = available_with(platform, exists);
    let not_found = |name: &str| {
        let others: Vec<String> = available.iter().map(|a| a.to_string()).collect();
        let hint = if others.is_empty() {
            String::new()
        } else {
            tr!("可以改用：{names}", names = crate::i18n::list(&available.iter().map(|a| label(a)).collect::<Vec<_>>()))
        };
        CommandError::tool_not_found(tr!("没有找到 {name}。{hint}", name = label(name), hint)).with_file(|f| {
            f.tool = Some(label(name));
            f.candidates = others;
        })
    };
    match setting.filter(|s| !s.is_empty()) {
        Some(app) => match known_for(platform).iter().find(|a| **a == app) {
            Some(found) if available.contains(found) => Ok(found),
            _ => Err(not_found(app)),
        },
        None => available.first().copied().ok_or_else(|| not_found(known_for(platform).first().copied().unwrap_or("terminal"))),
    }
}

/// Whether a terminal exists on this computer.
pub fn exists_here(app: &str) -> bool {
    match app {
        "terminal" => ["/System/Applications/Utilities/Terminal.app", "/Applications/Utilities/Terminal.app"].iter().any(|p| Path::new(p).exists()),
        "iterm" => {
            let home = std::env::var("HOME").unwrap_or_default();
            ["/Applications/iTerm.app".to_string(), format!("{home}/Applications/iTerm.app")].iter().any(|p| Path::new(p).exists())
        }
        "windows_terminal" => find_in_path("wt.exe") || windows_apps_dir().map(|d| d.join("wt.exe").exists()).unwrap_or(false),
        "powershell" => find_in_path("powershell.exe"),
        "cmd" => true,
        _ => false,
    }
}

fn windows_apps_dir() -> Option<std::path::PathBuf> {
    std::env::var_os("LOCALAPPDATA").map(|l| Path::new(&l).join("Microsoft").join("WindowsApps"))
}

fn find_in_path(name: &str) -> bool {
    std::env::var_os("PATH").map(|paths| std::env::split_paths(&paths).any(|d| d.join(name).is_file())).unwrap_or(false)
}

pub fn platform() -> &'static str {
    match std::env::consts::OS {
        "macos" => "macos",
        "windows" => "windows",
        _ => "linux",
    }
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct TerminalInfo {
    pub id: String,
    pub name: String,
    pub available: bool,
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct TerminalList {
    pub terminals: Vec<TerminalInfo>,
    /// What is used when nothing is chosen (None when no terminal was found).
    pub default: Option<String>,
}

pub fn list() -> TerminalList {
    let plat = platform();
    let terminals = known_for(plat)
        .iter()
        .map(|a| TerminalInfo { id: a.to_string(), name: label(a), available: exists_here(a) })
        .collect();
    TerminalList { terminals, default: choose(None, plat, &exists_here).ok().map(str::to_string) }
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct Opened {
    pub app: String,
    pub name: String,
    pub dir: String,
}

/// The folder to open: `path` itself when it is a folder, its parent when it is a file.
pub fn folder_of(path: &str) -> Result<String, CommandError> {
    let p = Path::new(path);
    let dir = if p.is_dir() {
        p.to_path_buf()
    } else if p.is_file() {
        p.parent().map(Path::to_path_buf).ok_or_else(|| CommandError::other(tr!("找不到所在目录：{path}", path)))?
    } else {
        return Err(CommandError::with_kind(crate::svn::error::ErrorKind::NotFound, tr!("目录不存在：{path}", path)));
    };
    Ok(dir.to_string_lossy().into_owned())
}

/// Open `dir` in the terminal of the settings (`setting`).
pub async fn open(setting: Option<String>, dir: String) -> Result<Opened, CommandError> {
    let folder = folder_of(&dir)?;
    let plat = platform();
    let app = choose(setting.as_deref(), plat, &exists_here)?;
    let plan = plan(app, plat, &folder)?;
    let spawned = tokio::task::spawn_blocking(move || launch(&plan)).await.map_err(|e| CommandError::other(e.to_string()))?;
    spawned?;
    Ok(Opened { app: app.to_string(), name: label(app), dir: folder })
}

fn launch(plan: &Plan) -> Result<(), CommandError> {
    let mut cmd = std::process::Command::new(&plan.program);
    cmd.args(&plan.args).stdin(std::process::Stdio::null()).stdout(std::process::Stdio::null()).stderr(std::process::Stdio::null());
    if let Some(cwd) = &plan.cwd {
        cmd.current_dir(cwd);
    }
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NEW_CONSOLE: u32 = 0x00000010;
        if plan.app != "windows_terminal" {
            cmd.creation_flags(CREATE_NEW_CONSOLE);
        }
    }
    let fail = |e: std::io::Error| {
        if e.kind() == std::io::ErrorKind::NotFound {
            CommandError::tool_not_found(tr!("没有找到 {name}", name = label(&plan.app))).with_file(|f| f.tool = Some(label(&plan.app)))
        } else {
            CommandError::other(tr!("没能打开 {name}：{error}", name = label(&plan.app), error = e))
        }
    };
    if plan.program == "open" {
        // `open` returns at once; a failing exit code means the application is not there.
        let status = cmd.status().map_err(fail)?;
        if !status.success() {
            return Err(CommandError::tool_not_found(tr!("没有找到 {name}", name = label(&plan.app))).with_file(|f| f.tool = Some(label(&plan.app))));
        }
        return Ok(());
    }
    let mut child = cmd.spawn().map_err(fail)?;
    std::thread::spawn(move || {
        let _ = child.wait();
    });
    Ok(())
}
