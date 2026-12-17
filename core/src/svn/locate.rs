// OpenSvn original code. Implements PLAN.md section 5.5 (SVN detection order).

use serde::Serialize;
use std::path::{Path, PathBuf};
#[cfg(unix)]
use std::time::Duration;
#[cfg(unix)]
use tokio::process::Command;
#[cfg(unix)]
use tokio::time::timeout;

use super::executor::probe_version;

/// Minimum supported svn (wc.db format 31 and `--xml` everywhere).
pub const MIN_VERSION: (u32, u32) = (1, 8);
#[cfg(unix)]
const LOGIN_SHELL_TIMEOUT: Duration = Duration::from_secs(5);

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Source {
    Custom,
    Bundled,
    KnownPath,
    LoginShell,
    Path,
}

#[derive(Debug, Clone, Serialize)]
pub struct InstallHint {
    /// "brew" | "homebrew_missing" | "linux_command" | "windows_tortoise" | "manual"
    pub method: String,
    /// A command the user can copy (never executed by the app, except `brew`).
    pub command: Option<String>,
    /// Official page to open / read.
    pub url: Option<String>,
    /// Human readable explanation (Simplified Chinese).
    pub note: String,
}

#[derive(Debug, Clone, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum SvnDetection {
    Found {
        path: String,
        version: String,
        source: Source,
    },
    TooOld {
        path: String,
        version: String,
    },
    NotFound {
        os: String,
        has_brew: bool,
        brew_path: Option<String>,
        linux_distro: Option<String>,
        install_hint: InstallHint,
    },
}

// ---------------------------------------------------------------- pure helpers

/// Parse the leading `major.minor[.patch]` of `svn --version --quiet`.
pub fn parse_version(text: &str) -> Option<(u32, u32, u32)> {
    let token = text.split_whitespace().next()?;
    let mut parts = token.split('.');
    let num = |s: Option<&str>| -> Option<u32> {
        let digits: String = s?.chars().take_while(|c| c.is_ascii_digit()).collect();
        digits.parse().ok()
    };
    let major = num(parts.next())?;
    let minor = num(parts.next())?;
    let patch = num(parts.next()).unwrap_or(0);
    Some((major, minor, patch))
}

pub fn version_is_supported(version: (u32, u32, u32)) -> bool {
    (version.0, version.1) >= MIN_VERSION
}

/// Well-known svn locations for an OS name as in `std::env::consts::OS`.
pub fn known_paths(os: &str) -> Vec<PathBuf> {
    let list: &[&str] = match os {
        "macos" => &[
            "/opt/homebrew/bin/svn",
            "/usr/local/bin/svn",
            "/opt/local/bin/svn",
            "/usr/bin/svn",
        ],
        "windows" => &[
            r"C:\Program Files\TortoiseSVN\bin\svn.exe",
            r"C:\Program Files\SlikSvn\bin\svn.exe",
            r"C:\Program Files\Subversion\bin\svn.exe",
        ],
        _ => &["/usr/bin/svn", "/usr/local/bin/svn"],
    };
    list.iter().map(PathBuf::from).collect()
}

/// `(ID, ID_LIKE...)` from the text of /etc/os-release, lower-cased.
pub fn parse_os_release(content: &str) -> Option<(String, Vec<String>)> {
    let mut id = None;
    let mut like = Vec::new();
    for line in content.lines() {
        let line = line.trim();
        let Some((key, value)) = line.split_once('=') else {
            continue;
        };
        let value = value.trim().trim_matches('"').trim_matches('\'').to_lowercase();
        match key {
            "ID" => id = Some(value),
            "ID_LIKE" => like = value.split_whitespace().map(str::to_string).collect(),
            _ => {}
        }
    }
    id.map(|id| (id, like))
}

/// Package-manager command for a distribution (matched on ID, then ID_LIKE).
pub fn linux_install_command(id: &str, like: &[String]) -> Option<&'static str> {
    let ids = std::iter::once(id).chain(like.iter().map(String::as_str));
    for candidate in ids {
        let command = match candidate {
            "debian" | "ubuntu" | "linuxmint" | "pop" | "raspbian" | "kali" => {
                "sudo apt install subversion"
            }
            "fedora" | "rhel" | "centos" | "rocky" | "almalinux" | "ol" => {
                "sudo dnf install subversion"
            }
            "arch" | "manjaro" | "endeavouros" => "sudo pacman -S subversion",
            "opensuse" | "opensuse-leap" | "opensuse-tumbleweed" | "suse" | "sles" => {
                "sudo zypper install subversion"
            }
            "alpine" => "sudo apk add subversion",
            _ => continue,
        };
        return Some(command);
    }
    None
}

pub const HOMEBREW_INSTALL_COMMAND: &str =
    r#"/bin/bash -c "$(curl -fsSL https://raw.githubusercontent.com/Homebrew/install/HEAD/install.sh)""#;

/// Last absolute-path line of a login shell's `command -v svn` output (rc files
/// may print banners before it).
pub fn parse_command_v_output(output: &str) -> Option<PathBuf> {
    output
        .lines()
        .map(str::trim)
        .rev()
        .find(|line| line.starts_with('/'))
        .map(PathBuf::from)
}

fn build_install_hint(os: &str, has_brew: bool, distro: Option<&(String, Vec<String>)>) -> InstallHint {
    match os {
        "macos" if has_brew => InstallHint {
            method: "brew".into(),
            command: Some("brew install subversion".into()),
            url: None,
            note: "检测到 Homebrew，可以一键安装 Subversion（不需要管理员密码）。".into(),
        },
        "macos" => InstallHint {
            method: "homebrew_missing".into(),
            command: Some(HOMEBREW_INSTALL_COMMAND.into()),
            url: Some("https://brew.sh".into()),
            note: "未检测到 Homebrew。请复制下面的官方安装命令到「终端」执行（需要管理员密码，所以不在应用内静默运行），装好后回来点「重新检测」。也可以改用 MacPorts。".into(),
        },
        "windows" => InstallHint {
            method: "windows_tortoise".into(),
            command: None,
            url: Some("https://sliksvn.com/download/".into()),
            note: "需要 svn 1.8 及以上的命令行工具，任意来源都可以。推荐安装 SlikSVN（免费、纯命令行）；已装 TortoiseSVN 的，重新运行安装程序并勾选「command line client tools」。装好后点「重新检测」，或手动指定 svn.exe。".into(),
        },
        "linux" => {
            let command = distro.and_then(|(id, like)| linux_install_command(id, like));
            InstallHint {
                method: "linux_command".into(),
                command: command.map(str::to_string),
                url: None,
                note: if command.is_some() {
                    "请复制命令到终端执行（需要 sudo，所以应用不会代为执行），完成后点「重新检测」。".into()
                } else {
                    "无法识别发行版，请使用系统的包管理器安装 subversion。".into()
                },
            }
        }
        _ => InstallHint {
            method: "manual".into(),
            command: None,
            url: None,
            note: "请安装 Subversion（svn 命令行客户端）后重新检测。".into(),
        },
    }
}

// ------------------------------------------------------------------ OS probing

pub fn brew_path() -> Option<PathBuf> {
    if cfg!(target_os = "macos") {
        ["/opt/homebrew/bin/brew", "/usr/local/bin/brew"]
            .iter()
            .map(PathBuf::from)
            .find(|p| p.is_file())
    } else {
        None
    }
}

fn read_linux_distro() -> Option<(String, Vec<String>)> {
    if !cfg!(target_os = "linux") {
        return None;
    }
    let content = std::fs::read_to_string("/etc/os-release")
        .or_else(|_| std::fs::read_to_string("/usr/lib/os-release"))
        .ok()?;
    parse_os_release(&content)
}

/// On macOS /usr/bin/svn can be a shim that pops up the Command Line Tools
/// installer when executed. Only touch it if the tools are really installed.
#[cfg(target_os = "macos")]
async fn macos_cli_tools_installed() -> bool {
    Command::new("xcode-select")
        .arg("-p")
        .output()
        .await
        .map(|o| o.status.success())
        .unwrap_or(false)
}

#[cfg(unix)]
async fn login_shell_svn() -> Option<PathBuf> {
    let shell = std::env::var("SHELL")
        .ok()
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| "/bin/sh".to_string());
    let mut cmd = Command::new(shell);
    cmd.args(["-lc", "command -v svn"]);
    cmd.stdin(std::process::Stdio::null());
    cmd.kill_on_drop(true);
    let output = timeout(LOGIN_SHELL_TIMEOUT, cmd.output()).await.ok()?.ok()?;
    if !output.status.success() {
        return None;
    }
    parse_command_v_output(&String::from_utf8_lossy(&output.stdout))
}

#[cfg(not(unix))]
async fn login_shell_svn() -> Option<PathBuf> {
    None
}

/// M2: windows bundled runtime. The runtime sits next to `opensvn-core` itself:
/// packaged, that is `<app>/resources/svn-runtime/svn.exe` (electron-builder
/// `extraResources` puts `opensvn-core` in `resources/`); in development it would be
/// `core/target/debug/svn-runtime/svn.exe`. SHA-256 verification is still part of M2.
fn bundled_runtime() -> Option<PathBuf> {
    if !cfg!(windows) {
        return None;
    }
    let exe = std::env::current_exe().ok()?;
    let candidate = exe.parent()?.join("svn-runtime").join("svn.exe");
    candidate.is_file().then_some(candidate)
}

// ------------------------------------------------------------------- detection

enum Probe {
    Ok(String),
    TooOld(String),
    Unusable,
}

async fn probe(path: &Path) -> Probe {
    match probe_version(path).await {
        Ok(version) => match parse_version(&version) {
            Some(parsed) if version_is_supported(parsed) => Probe::Ok(version),
            Some(_) => Probe::TooOld(version),
            None => Probe::Unusable,
        },
        Err(_) => Probe::Unusable,
    }
}

/// Run the PLAN.md 5.5 detection order. `custom` is the user-configured path.
pub async fn detect(custom: Option<&str>) -> SvnDetection {
    let os = std::env::consts::OS;
    let mut too_old: Option<(String, String)> = None;

    macro_rules! try_candidate {
        ($path:expr, $source:expr) => {{
            let path: PathBuf = $path;
            match probe(&path).await {
                Probe::Ok(version) => {
                    return SvnDetection::Found {
                        path: path.to_string_lossy().into_owned(),
                        version,
                        source: $source,
                    }
                }
                Probe::TooOld(version) => {
                    if too_old.is_none() {
                        too_old = Some((path.to_string_lossy().into_owned(), version));
                    }
                }
                Probe::Unusable => {}
            }
        }};
    }

    // (1) user configured
    if let Some(custom) = custom.map(str::trim).filter(|s| !s.is_empty()) {
        try_candidate!(PathBuf::from(custom), Source::Custom);
    }
    // (2) bundled runtime (Windows, M2)
    if let Some(bundled) = bundled_runtime() {
        try_candidate!(bundled, Source::Bundled);
    }
    // (3) well-known locations
    for candidate in known_paths(os) {
        if !candidate.is_file() {
            continue;
        }
        #[cfg(target_os = "macos")]
        if candidate == Path::new("/usr/bin/svn") && !macos_cli_tools_installed().await {
            continue;
        }
        try_candidate!(candidate, Source::KnownPath);
    }
    // (4) login shell PATH (unix)
    if let Some(found) = login_shell_svn().await {
        try_candidate!(found, Source::LoginShell);
    }
    // (5) plain `svn` on PATH
    try_candidate!(PathBuf::from("svn"), Source::Path);

    if let Some((path, version)) = too_old {
        return SvnDetection::TooOld { path, version };
    }

    let brew = brew_path();
    let distro = read_linux_distro();
    let has_brew = brew.is_some();
    SvnDetection::NotFound {
        os: os.to_string(),
        has_brew,
        brew_path: brew.map(|p| p.to_string_lossy().into_owned()),
        linux_distro: distro.as_ref().map(|(id, _)| id.clone()),
        install_hint: build_install_hint(os, has_brew, distro.as_ref()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_versions() {
        assert_eq!(parse_version("1.14.5\n"), Some((1, 14, 5)));
        assert_eq!(parse_version("1.9.7"), Some((1, 9, 7)));
        assert_eq!(parse_version("1.14"), Some((1, 14, 0)));
        assert_eq!(parse_version("1.8.0-WANdisco"), Some((1, 8, 0)));
        assert_eq!(parse_version("1.14.2 (r1)"), Some((1, 14, 2)));
        assert_eq!(parse_version(""), None);
        assert_eq!(parse_version("garbage"), None);
    }

    #[test]
    fn enforces_minimum_version() {
        assert!(version_is_supported((1, 8, 0)));
        assert!(version_is_supported((1, 14, 5)));
        assert!(version_is_supported((2, 0, 0)));
        assert!(!version_is_supported((1, 7, 22)));
        assert!(!version_is_supported((1, 6, 0)));
    }

    #[test]
    fn candidate_lists_per_os() {
        let mac = known_paths("macos");
        assert_eq!(mac[0], PathBuf::from("/opt/homebrew/bin/svn"));
        assert_eq!(mac.len(), 4);
        assert!(mac.contains(&PathBuf::from("/opt/local/bin/svn")));
        let win = known_paths("windows");
        assert_eq!(win.len(), 3);
        assert!(win[0].to_string_lossy().contains("TortoiseSVN"));
        let linux = known_paths("linux");
        assert_eq!(linux, vec![PathBuf::from("/usr/bin/svn"), PathBuf::from("/usr/local/bin/svn")]);
    }

    #[test]
    fn parses_os_release() {
        let ubuntu = "NAME=\"Ubuntu\"\nVERSION=\"22.04\"\nID=ubuntu\nID_LIKE=debian\n";
        let (id, like) = parse_os_release(ubuntu).unwrap();
        assert_eq!(id, "ubuntu");
        assert_eq!(like, vec!["debian"]);
        let manjaro = "ID=manjaro\nID_LIKE=\"arch\"\n";
        assert_eq!(parse_os_release(manjaro).unwrap().1, vec!["arch"]);
        assert!(parse_os_release("NAME=x\n").is_none());
    }

    #[test]
    fn maps_distro_to_install_command() {
        assert_eq!(linux_install_command("ubuntu", &[]), Some("sudo apt install subversion"));
        assert_eq!(linux_install_command("fedora", &[]), Some("sudo dnf install subversion"));
        assert_eq!(linux_install_command("arch", &[]), Some("sudo pacman -S subversion"));
        // derivative resolved through ID_LIKE
        assert_eq!(
            linux_install_command("zorin", &["ubuntu".to_string(), "debian".to_string()]),
            Some("sudo apt install subversion")
        );
        assert_eq!(linux_install_command("nixos", &[]), None);
    }

    #[test]
    fn command_v_output_ignores_banners() {
        assert_eq!(
            parse_command_v_output("Welcome!\n/opt/homebrew/bin/svn\n"),
            Some(PathBuf::from("/opt/homebrew/bin/svn"))
        );
        assert_eq!(parse_command_v_output("svn not found\n"), None);
        assert_eq!(parse_command_v_output(""), None);
    }

    #[test]
    fn install_hints() {
        assert_eq!(build_install_hint("macos", true, None).method, "brew");
        let no_brew = build_install_hint("macos", false, None);
        assert_eq!(no_brew.method, "homebrew_missing");
        assert!(no_brew.command.unwrap().contains("Homebrew/install"));
        assert_eq!(build_install_hint("windows", false, None).method, "windows_tortoise");
        let d = ("debian".to_string(), vec![]);
        assert_eq!(
            build_install_hint("linux", false, Some(&d)).command.as_deref(),
            Some("sudo apt install subversion")
        );
    }

    #[tokio::test]
    async fn detect_with_bogus_custom_path_does_not_report_it_as_custom() {
        let result = detect(Some("/definitely/not/svn")).await;
        if let SvnDetection::Found { source, .. } = result {
            assert_ne!(source, Source::Custom);
        }
    }

    #[test]
    fn detection_serializes_with_kind_tag() {
        let found = SvnDetection::Found {
            path: "/x/svn".into(),
            version: "1.14.5".into(),
            source: Source::KnownPath,
        };
        let json = serde_json::to_string(&found).unwrap();
        assert!(json.contains("\"kind\":\"found\""));
        assert!(json.contains("\"source\":\"known_path\""));
    }
}
