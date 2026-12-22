// OpenSvn original code. Start-at-login and firewall: OpenSvn only writes out the text and the
// commands; the user runs them (no administrator rights are used or asked for here).

use serde::Serialize;

use super::config::home_dir;

pub const LAUNCHD_LABEL: &str = "com.opensvn.svnserve";
pub const WINDOWS_SERVICE: &str = "OpenSvnSvnserve";
pub const FIREWALL_RULE: &str = "OpenSvn svnserve";

#[derive(Debug, Clone, Serialize)]
pub struct Autostart {
    /// `macos` | `windows` | `unsupported`
    pub platform: String,
    /// The launchd plist (macOS); empty elsewhere.
    pub plist_text: String,
    pub plist_path: String,
    /// Commands to run, in order, to turn start-at-login on.
    pub install_commands: Vec<String>,
    /// Commands to turn it off again.
    pub remove_commands: Vec<String>,
    pub note: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct Firewall {
    pub platform: String,
    /// A URL that opens the system settings page (macOS); empty elsewhere.
    pub settings_url: String,
    pub install_commands: Vec<String>,
    pub remove_commands: Vec<String>,
    pub note: String,
}

fn xml_escape(text: &str) -> String {
    text.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;")
}

/// Quote for a POSIX shell.
fn sh_quote(text: &str) -> String {
    format!("'{}'", text.replace('\'', "'\\''"))
}

pub fn launchd_plist(svnserve: &str, root: &str, port: u16, host: &str, log: &str) -> String {
    let args = [
        svnserve.to_string(),
        "-d".into(),
        "--foreground".into(),
        "-r".into(),
        root.into(),
        "--listen-port".into(),
        port.to_string(),
        "--listen-host".into(),
        host.into(),
    ];
    let items: String = args.iter().map(|a| format!("    <string>{}</string>\n", xml_escape(a))).collect();
    format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n\
<!DOCTYPE plist PUBLIC \"-//Apple//DTD PLIST 1.0//EN\" \"http://www.apple.com/DTDs/PropertyList-1.0.dtd\">\n\
<plist version=\"1.0\">\n\
<dict>\n\
  <key>Label</key>\n  <string>{LAUNCHD_LABEL}</string>\n\
  <key>ProgramArguments</key>\n  <array>\n{items}  </array>\n\
  <key>EnvironmentVariables</key>\n  <dict>\n    <key>LC_ALL</key>\n    <string>en_US.UTF-8</string>\n  </dict>\n\
  <key>RunAtLoad</key>\n  <true/>\n\
  <key>KeepAlive</key>\n  <true/>\n\
  <key>StandardErrorPath</key>\n  <string>{log}</string>\n\
  <key>StandardOutPath</key>\n  <string>{log}</string>\n\
</dict>\n\
</plist>\n",
        log = xml_escape(log),
    )
}

/// `platform` is `macos` or `windows`; `svnserve` the tool's path, `uid` the numeric user id (macOS).
pub fn autostart(platform: &str, svnserve: &str, root: &str, port: u16, host: &str, home: &str, uid: &str) -> Autostart {
    match platform {
        "macos" => {
            let plist_path = format!("{home}/Library/LaunchAgents/{LAUNCHD_LABEL}.plist");
            let log = format!("{home}/Library/Logs/opensvn-svnserve.log");
            let text = launchd_plist(svnserve, root, port, host, &log);
            let write = format!(
                "mkdir -p {dir} && cat > {path} <<'OPENSVN_PLIST'\n{text}OPENSVN_PLIST",
                dir = sh_quote(&format!("{home}/Library/LaunchAgents")),
                path = sh_quote(&plist_path),
            );
            Autostart {
                platform: platform.into(),
                plist_text: text,
                install_commands: vec![write, format!("launchctl bootstrap gui/{uid} {}", sh_quote(&plist_path))],
                remove_commands: vec![
                    format!("launchctl bootout gui/{uid}/{LAUNCHD_LABEL}"),
                    format!("rm {}", sh_quote(&plist_path)),
                ],
                plist_path,
                note: "登录后自动运行，不需要管理员密码。运行后再回来点「我已运行，重新检测」。自动运行的 svnserve 不随 OpenSvn 退出而停止；这时 OpenSvn 只检测它，不启停它。".into(),
            }
        }
        "windows" => {
            let bin = format!("\"\\\"{svnserve}\\\" --service -r \\\"{root}\\\" --listen-port {port} --listen-host {host}\"");
            Autostart {
                platform: platform.into(),
                plist_text: String::new(),
                plist_path: String::new(),
                install_commands: vec![
                    format!("sc create {WINDOWS_SERVICE} binPath= {bin} start= auto DisplayName= \"OpenSvn svnserve\""),
                    format!("sc start {WINDOWS_SERVICE}"),
                ],
                remove_commands: vec![format!("sc stop {WINDOWS_SERVICE}"), format!("sc delete {WINDOWS_SERVICE}")],
                note: "创建 Windows 服务需要在「以管理员身份运行」的命令提示符里执行，OpenSvn 不会替你运行。运行后再回来点「我已运行，重新检测」。".into(),
            }
        }
        _ => Autostart {
            platform: "unsupported".into(),
            plist_text: String::new(),
            plist_path: String::new(),
            install_commands: vec![],
            remove_commands: vec![],
            note: "这个系统暂不支持生成自动运行配置。".into(),
        },
    }
}

pub fn firewall(platform: &str, svnserve: &str, port: u16) -> Firewall {
    match platform {
        "macos" => Firewall {
            platform: platform.into(),
            settings_url: "x-apple.systempreferences:com.apple.preference.security?Firewall".into(),
            install_commands: vec![],
            remove_commands: vec![],
            note: format!(
                "打开「系统设置 > 网络 > 防火墙」。如果防火墙是关闭的，局域网内的电脑可以直接连接端口 {port}，不需要设置。\
防火墙开着时，在「选项」里点「+」添加 {svnserve} 并选择「允许传入连接」。"
            ),
        },
        "windows" => Firewall {
            platform: platform.into(),
            settings_url: String::new(),
            install_commands: vec![format!(
                "netsh advfirewall firewall add rule name=\"{FIREWALL_RULE}\" dir=in action=allow protocol=TCP localport={port}"
            )],
            remove_commands: vec![format!("netsh advfirewall firewall delete rule name=\"{FIREWALL_RULE}\"")],
            note: "需要在「以管理员身份运行」的命令提示符里执行，OpenSvn 不会替你运行。".into(),
        },
        _ => Firewall {
            platform: "unsupported".into(),
            settings_url: String::new(),
            install_commands: vec![],
            remove_commands: vec![],
            note: "这个系统暂不支持生成防火墙配置。".into(),
        },
    }
}

pub fn current_platform() -> &'static str {
    if cfg!(target_os = "macos") {
        "macos"
    } else if cfg!(windows) {
        "windows"
    } else {
        "unsupported"
    }
}

#[cfg(unix)]
pub fn current_uid() -> String {
    // SAFETY: getuid has no preconditions.
    unsafe { libc::getuid() }.to_string()
}

#[cfg(not(unix))]
pub fn current_uid() -> String {
    String::new()
}

pub fn autostart_here(svnserve: &str, root: &str, port: u16, host: &str) -> Autostart {
    autostart(current_platform(), svnserve, root, port, host, &home_dir().to_string_lossy(), &current_uid())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn launchd_text_and_commands() {
        let a = autostart("macos", "/opt/homebrew/bin/svnserve", "/Users/a & b/SvnRepos", 3690, "127.0.0.1", "/Users/a", "501");
        assert!(a.plist_text.contains("<string>/opt/homebrew/bin/svnserve</string>"));
        assert!(a.plist_text.contains("<string>--foreground</string>"));
        assert!(a.plist_text.contains("/Users/a &amp; b/SvnRepos"), "paths are XML-escaped");
        assert!(a.plist_text.contains("<string>127.0.0.1</string>"), "the listen host is the node's setting");
        assert!(a.plist_text.contains("<key>RunAtLoad</key>"));
        // Hook messages in Chinese need svnserve itself in a UTF-8 locale.
        assert!(a.plist_text.contains("<key>LC_ALL</key>\n    <string>en_US.UTF-8</string>"));
        assert!(a.install_commands.iter().any(|c| c.starts_with("launchctl bootstrap gui/501 ")));
        assert!(a.remove_commands[0].contains("bootout"));
        assert_eq!(a.plist_path, "/Users/a/Library/LaunchAgents/com.opensvn.svnserve.plist");
    }

    #[test]
    fn windows_commands() {
        let a = autostart("windows", "C:\\SlikSvn\\bin\\svnserve.exe", "D:\\SvnRepos", 3691, "0.0.0.0", "", "");
        assert!(a.install_commands[0].starts_with("sc create OpenSvnSvnserve binPath= "));
        assert!(a.install_commands[0].contains("--listen-port 3691"));
        assert!(a.install_commands[0].contains("start= auto"));
        let f = firewall("windows", "", 3691);
        assert!(f.install_commands[0].contains("netsh advfirewall firewall add rule"));
        assert!(f.install_commands[0].contains("localport=3691"));
        let f = firewall("macos", "/x/svnserve", 3690);
        assert!(f.settings_url.starts_with("x-apple.systempreferences:"));
        assert!(f.note.contains("/x/svnserve"));
    }
}
