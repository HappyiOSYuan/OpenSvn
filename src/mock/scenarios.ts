/** Demo-mode scenarios: one per design board. Tests screenshot every entry via ?scenario=<name>[&theme=dark]. */
export interface ScenarioInfo {
  name: string;
  /** Board title in DesignMockups/full-a (or main-d3-opt). */
  board: string;
  /** Theme used when the URL has no ?theme=. */
  theme?: "light" | "dark";
  /** Suggested window size for the screenshot. */
  size?: [number, number];
}

export const scenarios: ScenarioInfo[] = [
  { name: "welcome", board: "欢迎 / 没有工作副本（浅色）" },
  { name: "welcome-small", board: "欢迎 / 没有工作副本（最小窗口）", size: [960, 600] },
  { name: "setup-checking", board: "安装向导：检测中（浅色）" },
  { name: "setup-brew", board: "安装向导：macOS 已装 Homebrew，未找到 svn（浅色）" },
  { name: "setup-brew-dark", board: "安装向导：macOS 已装 Homebrew，未找到 svn（深色）", theme: "dark" },
  { name: "setup-installing", board: "安装向导：安装中（浅色）" },
  { name: "setup-install-failed", board: "安装向导：安装失败（浅色）" },
  { name: "setup-no-brew", board: "安装向导：macOS 未装 Homebrew（浅色）" },
  { name: "setup-linux", board: "安装向导：Linux（浅色）" },
  { name: "setup-too-old", board: "安装向导：版本过低（浅色）" },
  { name: "setup-windows", board: "安装向导：Windows 内置运行时异常（浅色）" },
  { name: "checkout", board: "检出仓库对话框（浅色）" },
  { name: "checkout-progress", board: "检出中对话框（浅色）" },
  { name: "login", board: "登录对话框（浅色）" },
  { name: "cert", board: "证书确认对话框（浅色）" },
  { name: "settings", board: "设置页（浅色）" },
  { name: "settings-dark", board: "设置页（深色）", theme: "dark" },
  // ---- 工作区 / 提交 / 历史（第 2 批） ----
  { name: "workspace", board: "工作区（浅色，定稿）" },
  { name: "workspace-dark", board: "工作区（深色，定稿）", theme: "dark" },
  { name: "workspace-small", board: "工作区（最小窗口）", size: [960, 600] },
  { name: "ws-loading", board: "工作区：首次加载" },
  { name: "ws-refreshing", board: "工作区：刷新中" },
  { name: "ws-clean", board: "工作区：没有改动" },
  { name: "ws-error-locked", board: "工作区：命令出错" },
  { name: "ws-error-locked-dark", board: "工作区：命令出错（深色）", theme: "dark" },
  { name: "ws-error-empty", board: "工作区：无输出拦截提示" },
  { name: "ws-updating", board: "工作区：更新中" },
  { name: "ws-updated-conflict", board: "工作区：更新完成（含冲突）" },
  { name: "ws-revert-confirm", board: "工作区：还原确认对话框" },
  { name: "ws-revert-confirm-dark", board: "工作区：还原确认对话框（深色）", theme: "dark" },
  { name: "ws-delete-confirm", board: "工作区：删除未跟踪文件确认对话框" },
  { name: "ws-binary", board: "工作区：二进制文件差异" },
  { name: "ws-too-large", board: "工作区：超大文件差异" },
  { name: "commit", board: "提交（浅色，定稿）" },
  { name: "commit-submitting", board: "提交：提交中" },
  { name: "commit-submitting-small", board: "提交：提交中（最小窗口）", size: [960, 600] },
  { name: "commit-success", board: "提交：提交成功" },
  { name: "commit-out-of-date", board: "提交：失败（版本过旧）" },
  { name: "commit-out-of-date-dark", board: "提交：失败（版本过旧，深色）", theme: "dark" },
  { name: "commit-history", board: "提交：提交说明历史" },
  { name: "history", board: "历史与逐行追溯（浅色，定稿）" },
  { name: "history-dark", board: "历史与逐行追溯（深色，定稿）", theme: "dark" },
  { name: "history-loading-more", board: "历史：加载更多" },
  { name: "history-diff", board: "历史：差异模式" },
  { name: "history-empty", board: "历史：筛选无结果" },
  { name: "history-incoming", board: "历史：传入日志模式（设计稿无对应画板）" },
  { name: "settings-accounts", board: "设置页：已保存的账号（设计稿无对应画板）" },
  { name: "settings-accounts-small", board: "设置页：已保存的账号（最小窗口）", size: [960, 600] },
  { name: "settings-accounts-dark", board: "设置页：已保存的账号（深色）", theme: "dark" },
  { name: "settings-accounts-empty", board: "设置页：没有保存的账号" },
  { name: "settings-account-remove-confirm", board: "设置页：清除账号确认对话框" },
  // ---- 第 3 批：按路径看历史 / 已保存的账号 ----
  { name: "ws-context-menu", board: "工作区：文件右键菜单（设计稿无对应画板）" },
  { name: "history-path", board: "历史：仅看某个文件（设计稿无对应画板）" },
  { name: "history-path-small", board: "历史：仅看某个文件（最小窗口）", size: [960, 600] },
  { name: "history-path-long", board: "历史：仅看某个文件（长路径）" },
];

export const scenarioNames = scenarios.map((s) => s.name);
