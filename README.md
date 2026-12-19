# OpenSvn

<p align="center"><img src="docs/images/logo.gif" width="720" alt="OpenSvn"></p>

OpenSvn 是 macOS 和 Windows 上的 SVN 桌面客户端，覆盖日常的「看改动、提交、更新、查历史」。界面是简体中文，有浅色和深色两套主题。

它调用你电脑上安装的官方 `svn` 命令行，用 `--xml` 读取结果，不自己实现 SVN 协议，也不改动 `.svn` 里的数据，所以工作副本和 TortoiseSVN、Cornerstone、命令行完全通用。

## 功能

### 工作区：我改了什么
- 改动按冲突、修改、新增、未跟踪、缺失分组，冲突排在最前，每组显示数量
- 按状态筛选，按文件名或路径搜索；支持 Cmd / Ctrl 多选和 Shift 连选
- 差异可以并排或行内显示；二进制文件和超大文件单独提示，超大文件可以选择「仍要显示」；冲突标记行高亮；长差异只渲染看得见的部分，大文件也不卡
- 还原、加入版本控制、清理（cleanup）、删除未跟踪文件（移到回收站，可以找回）
- 差异里显示属性改动（例如 `svn:ignore`）：属性名、新增 / 修改 / 删除、旧值和新值
- 文件右键「查看此文件的历史」
- 窗口重新获得焦点时自动刷新；先显示上次的结果，后台再更新

### 提交
- 要提交的文件按文件夹树显示，逐层缩进；文件夹复选框可以全选或半选
- 冲突、未跟踪、缺失的文件单独列在「不能提交」里，写明原因，未跟踪文件可以直接加入
- 提交说明自动存草稿，切换页面不丢；可以从历史说明里选一条
- 提交时显示真实进度：整理文件、上传文件内容（已上传 / 总数）、服务器完成提交
- 版本过旧时提示先更新，更新后说明还在

### 更新
- 显示更新进度，完成后提示更新到哪个版本、改了多少文件、有几个冲突，冲突文件标红
- 顶部提示服务器上有几个新版本，可以先看传入日志再决定是否更新

### 冲突解决
- 更新后出现冲突时，工作区顶部提示冲突数量，可以只看冲突；每个冲突文件标出类型：文本（已选 / 共几处）、属性、树冲突、二进制
- 文本冲突在工作区下半区逐块处理：用我的、用服务器的、两边都留、原位手动编辑，可以展开共同的基础版本对照；也可以整文件处理（只动冲突块，或整个文件用我的 / 用服务器的 / 回到基础版本）
- 属性冲突并排显示原来的值、我的值、服务器的值，可以直接编辑最终值
- 树冲突用中文说明发生了什么（例如「本地修改了文件，服务器删除了它」），只给出 svn 实际支持的处理方式，并写明每种的后果
- 二进制文件冲突整文件选择用哪一边
- 会丢掉本地改动的处理（整个文件用服务器的、回到基础版本、接受服务器的删除等）执行前先把你的版本复制一份移到废纸篓 / 回收站，并在确认框里写明
- 提交页「不能提交」里的冲突文件可以一键跳去解决

### 历史
- 提交日志分页加载，按关键词、作者、时间范围（7 / 30 / 90 天 / 全部）筛选
- 只看某个文件的历史；传入日志也可以只看某个文件
- 每个版本的改动文件、差异，以及逐行追溯（blame）：同一版本的连续行合并显示，点版本号跳到那个版本

### 工作副本和账号
- 侧栏管理多个工作副本，可以打开本地已有的，也可以从服务器检出
- 连接需要登录的服务器时弹出登录框；勾选「记住密码」后由 svn 保存到系统钥匙串（Windows 上是系统凭据加密），OpenSvn 自己不保存密码
- 自签名证书会显示指纹，由你选择仅本次信任或永久信任
- 设置里可以查看和清除已保存的账号

### 其他
- 中文路径和中文提交说明统一按 UTF-8 处理
- 浅色、深色、跟随系统三种外观；macOS 侧栏半透明，Windows 11 使用 Mica 背景
- 启动时检测 svn：macOS 上装了 Homebrew 可以在应用里一键安装 svn；没有找到时给出各系统的安装方法

## 安装

到 [Releases](https://github.com/HappyiOSYuan/OpenSvn/releases) 下载对应的安装包：

| 系统 | 文件 |
|---|---|
| macOS（Apple 芯片） | `OpenSvn-<版本>-mac-arm64.dmg` |
| macOS（Intel） | `OpenSvn-<版本>-mac-x64.dmg` |
| Windows 10 / 11（64 位） | `OpenSvn-<版本>-win-x64.exe` |

安装包没有经过 Apple 公证和 Windows 代码签名，第一次打开时系统会拦一下：

- **macOS**：把 OpenSvn 拖进「应用程序」后打开，如果提示无法验证开发者，到「系统设置 → 隐私与安全性」页面下方点「仍要打开」。也可以在终端执行 `xattr -dr com.apple.quarantine /Applications/OpenSvn.app` 后再打开。
- **Windows**：如果出现「Windows 已保护你的电脑」，点「更多信息 → 仍要运行」。

### 还需要安装 svn

OpenSvn 使用本机的 svn 命令行（1.8 及以上）：

- **macOS**：`brew install subversion`。装了 Homebrew 的话，OpenSvn 首次启动时可以直接帮你安装。
- **Windows**：安装任意 svn 命令行工具（svn.exe）即可，不一定要装 TortoiseSVN：
  - 推荐 [SlikSVN](https://sliksvn.com/download/)：免费的纯命令行版，按默认位置安装后自动找到
  - 已装 TortoiseSVN：重新运行它的安装程序，勾选「command line client tools」
  - VisualSVN、Scoop、Chocolatey 等装的 svn，只要在 PATH 里也能找到；否则在 OpenSvn 里手动指定 `svn.exe` 的位置

  装好后在 OpenSvn 里点「重新检测」。

## 从源码构建

需要 Node.js 20+、Rust（stable）和 svn。

```bash
npm install
npm run electron:dev      # 开发模式，改前端代码自动刷新
npm run dev:mock          # 只看界面，用演示数据，不需要 svn（浏览器打开 http://localhost:1420/?scenario=workspace）
npm run dist              # 打包成 .app / 可执行目录（不生成安装包）
npm run dist:installer    # 打包成当前系统的安装包（dmg / exe）
npm run install-app       # macOS：打包并安装到「应用程序」，替换旧版本后重新打开
```

测试：

```bash
cd core && cargo test     # 需要 svn 和 svnadmin；没有时相关测试自动跳过
npm run build             # 包含 vue-tsc 类型检查
```

## 结构

```
src/        界面：Vue 3 + TypeScript + Pinia
electron/   Electron 主进程：窗口、系统对话框、启动并守护后端进程
core/       Rust 后端 opensvn-core：调用 svn、解析 XML、登录与证书；通过标准输入输出与主进程通信，一行一个 JSON
```

设计方案和功能规划见 [docs/PLAN.md](docs/PLAN.md)。

## 已知限制

- Windows 版还没有在真机上完整测试过；Windows 暂不内置 svn，需要另外安装。
- 还没有分支切换与合并、贮藏、按 changelist 分组提交、操作前快照与撤销，这些在 [docs/PLAN.md](docs/PLAN.md) 的后续阶段。
- 冲突解决只处理 `svn update` 产生的冲突；合并（merge）还不支持。
- 没有自动更新，新版本需要到 Releases 下载。

## 许可

[AGPL-3.0](LICENSE)。`core/src/svn/` 中的部分代码改编自 [OrcaSVN](https://github.com/wustites/OrcaSVN)（MIT），见 [THIRD_PARTY_NOTICES.md](THIRD_PARTY_NOTICES.md)。
