// OpenSvn original code. Finds svnadmin / svnserve / svnlook / svnmucc / svnauthz on a node.
// Order (decisions.md item 1): next to the svn in use, common install places, PATH.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use serde::Serialize;

use super::node::{run_simple, Node, NodeResult};
use crate::svn::error::{CommandError, ErrorKind};

pub const REQUIRED: [&str; 3] = ["svnadmin", "svnserve", "svnlook"];
pub const OPTIONAL: [&str; 2] = ["svnmucc", "svnauthz"];

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct ToolInfo {
    pub name: String,
    pub path: String,
    pub version: String,
}

/// Tools found so far, by `<node id>:<tool>`.
static CACHE: Mutex<Option<HashMap<String, ToolInfo>>> = Mutex::new(None);
/// The directory the user named (node setting `tools_dir`); searched before the usual places.
static SEARCH_DIR: Mutex<String> = Mutex::new(String::new());

/// Set the user's tool directory (empty clears it). Forgets the tools found so far when it changes.
pub fn set_search_dir(dir: &str) {
    let Ok(mut current) = SEARCH_DIR.lock() else { return };
    if *current != dir {
        *current = dir.to_string();
        if let Ok(mut cache) = CACHE.lock() {
            *cache = None;
        }
    }
}

fn exe_name(name: &str, platform: &str) -> String {
    if platform == "windows" {
        format!("{name}.exe")
    } else {
        name.to_string()
    }
}

/// Directories to look in, best first. `svn_exe` is the svn executable in use.
pub fn search_dirs(platform: &str, svn_exe: Option<&Path>, path_var: Option<&str>) -> Vec<PathBuf> {
    let mut dirs: Vec<PathBuf> = Vec::new();
    let mut push = |p: PathBuf| {
        if !p.as_os_str().is_empty() && !dirs.contains(&p) {
            dirs.push(p);
        }
    };
    if let Some(exe) = svn_exe {
        if exe.components().count() > 1 {
            if let Some(parent) = exe.parent() {
                push(parent.to_path_buf());
            }
        }
    }
    if platform == "windows" {
        for base in ["C:\\Program Files", "C:\\Program Files (x86)"] {
            for sub in ["Subversion\\bin", "SlikSvn\\bin", "TortoiseSVN\\bin", "VisualSVN Server\\bin"] {
                push(PathBuf::from(base).join(sub));
            }
        }
    } else {
        for dir in ["/opt/homebrew/bin", "/usr/local/bin", "/opt/local/bin", "/usr/bin"] {
            push(PathBuf::from(dir));
        }
    }
    if let Some(var) = path_var {
        for dir in std::env::split_paths(var) {
            push(dir);
        }
    }
    dirs
}

fn probe(node: &dyn Node, path: &Path, name: &str) -> Option<ToolInfo> {
    // Not every tool takes --quiet (svnmucc does not); the first line says "<tool>, version X.Y.Z".
    let out = run_simple(node, path, &["--version"], std::time::Duration::from_secs(10)).ok()?;
    if !out.success() {
        return None;
    }
    let first = out.stdout.lines().next().unwrap_or("");
    let version = first
        .split_once("version ")
        .map(|(_, rest)| rest.split_whitespace().next().unwrap_or("").to_string())
        .unwrap_or_else(|| first.trim().to_string());
    Some(ToolInfo { name: name.to_string(), path: path.to_string_lossy().into_owned(), version })
}

fn search(node: &dyn Node, name: &str) -> Option<ToolInfo> {
    if !node.is_local() {
        let path = node.find_tool_path(name)?;
        return probe(node, Path::new(&path), name);
    }
    let svn = crate::svn::executor::configured_svn_executable();
    let path_var = std::env::var("PATH").ok();
    let file = exe_name(name, node.platform());
    let mut dirs = Vec::new();
    if let Some(custom) = SEARCH_DIR.lock().ok().map(|d| d.clone()).filter(|d| !d.is_empty()) {
        dirs.push(PathBuf::from(custom));
    }
    dirs.extend(search_dirs(node.platform(), Some(&svn), path_var.as_deref()));
    for dir in dirs {
        let candidate = dir.join(&file);
        if node.exists(&candidate) {
            if let Some(info) = probe(node, &candidate, name) {
                return Some(info);
            }
        }
    }
    None
}

/// Find one tool; a path found earlier is reused while the file is still there.
pub fn find(node: &dyn Node, name: &str, refresh: bool) -> Option<ToolInfo> {
    let key = format!("{}:{name}", node.id());
    if !refresh {
        let cache = CACHE.lock().ok()?;
        if let Some(info) = cache.as_ref().and_then(|c| c.get(&key)) {
            if node.exists(Path::new(&info.path)) {
                return Some(info.clone());
            }
        }
    }
    let found = search(node, name);
    if let (Some(info), Ok(mut cache)) = (&found, CACHE.lock()) {
        cache.get_or_insert_with(HashMap::new).insert(key, info.clone());
    }
    found
}

pub fn missing_error(name: &str) -> CommandError {
    CommandError::with_kind(
        ErrorKind::ToolMissing,
        format!("找不到 {name}。服务端管理需要带服务端工具（svnadmin、svnserve、svnlook）的 Subversion 发行版。"),
    )
}

/// A tool that must be there.
pub fn require(node: &dyn Node, name: &str) -> NodeResult<ToolInfo> {
    find(node, name, false).ok_or_else(|| node.missing_tool_error(name))
}

#[derive(Debug, Clone, Serialize)]
pub struct ToolEntry {
    pub name: String,
    pub required: bool,
    pub found: Option<ToolInfo>,
}

#[derive(Debug, Clone, Serialize)]
pub struct InstallNote {
    /// `brew` | `official_packages`
    pub method: String,
    pub command: Option<String>,
    pub url: Option<String>,
    pub note: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct ToolsReport {
    pub tools: Vec<ToolEntry>,
    /// Names of required tools that were not found.
    pub missing: Vec<String>,
    pub install: Option<InstallNote>,
}

pub fn install_note(os: &str) -> InstallNote {
    if os == "macos" {
        InstallNote {
            method: "brew".into(),
            command: Some("brew install subversion".into()),
            url: None,
            note: "用 Homebrew 安装 Subversion，会带上 svnadmin、svnserve、svnlook。安装在你自己的 Homebrew 目录，不需要管理员密码；OpenSvn 不会替你运行。".into(),
        }
    } else {
        InstallNote {
            method: "official_packages".into(),
            command: None,
            url: Some("https://subversion.apache.org/packages.html".into()),
            note: "找不到 svnserve。需要带服务端工具的 Subversion 发行版，请在官方 Apache Subversion 的二进制包页面选择。".into(),
        }
    }
}

pub fn report(node: &dyn Node, refresh: bool) -> ToolsReport {
    let mut tools = Vec::new();
    let mut missing = Vec::new();
    for (names, required) in [(&REQUIRED[..], true), (&OPTIONAL[..], false)] {
        for name in names {
            let found = find(node, name, refresh);
            if required && found.is_none() {
                missing.push(name.to_string());
            }
            tools.push(ToolEntry { name: name.to_string(), required, found });
        }
    }
    let install = (!missing.is_empty()).then(|| {
        if node.is_local() {
            install_note(if cfg!(target_os = "macos") { "macos" } else { "windows" })
        } else {
            let e = node.missing_tool_error("svnserve");
            let extra = e.remote.map(|b| *b).unwrap_or_default();
            InstallNote {
                method: "package_manager".into(),
                command: extra.fix_command,
                url: None,
                note: extra.fix_note.unwrap_or_else(|| "用系统的包管理器安装 subversion。".into()),
            }
        }
    });
    ToolsReport { tools, missing, install }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn svn_directory_comes_first() {
        let dirs = search_dirs("unix", Some(Path::new("/custom/bin/svn")), Some("/a:/b"));
        assert_eq!(dirs[0], PathBuf::from("/custom/bin"));
        assert!(dirs.contains(&PathBuf::from("/opt/homebrew/bin")));
        assert!(dirs.contains(&PathBuf::from("/a")));
        // A bare `svn` has no directory to add.
        let dirs = search_dirs("unix", Some(Path::new("svn")), None);
        assert_eq!(dirs[0], PathBuf::from("/opt/homebrew/bin"));
    }

    #[test]
    fn windows_lists_the_known_distributions() {
        let dirs = search_dirs("windows", Some(Path::new("C:\\x\\svn.exe")), None);
        let text: Vec<String> = dirs.iter().map(|d| d.to_string_lossy().into_owned()).collect();
        assert!(text.iter().any(|d| d.contains("SlikSvn")));
        assert!(text.iter().any(|d| d.contains("VisualSVN Server")));
        assert!(text.iter().any(|d| d.contains("TortoiseSVN")));
    }

    #[test]
    fn missing_tool_has_its_own_kind() {
        let e = missing_error("svnserve");
        assert_eq!(e.kind, ErrorKind::ToolMissing);
        assert!(e.message.contains("svnserve"));
        assert!(install_note("windows").url.unwrap().contains("subversion.apache.org"));
        assert_eq!(install_note("macos").command.as_deref(), Some("brew install subversion"));
    }
}
