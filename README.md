# OpenSvn

<p align="center"><img src="docs/images/logo.gif" width="720" alt="OpenSvn"></p>

OpenSvn 是 macOS 和 Windows 上的 SVN 桌面客户端。除了日常的「看改动、提交、更新、查历史」，它还补上了 svn 本身没有的安全网：破坏性操作前自动存快照、可以撤销更新和合并、可以把改动先贮藏起来。界面是简体中文，有浅色和深色两套主题。

它调用你电脑上安装的官方 `svn` 命令行，用 `--xml` 读取结果，不自己实现 SVN 协议，也不改动 `.svn` 里的数据，所以工作副本和 TortoiseSVN、Cornerstone、命令行完全通用。

## 功能

### 工作区：我改了什么
- 「改动 / 全部文件」两个视图切换
- **改动**：按冲突、修改、新增、未跟踪、缺失分组，冲突排在最前；改名和移动合成一行，显示「改名自 / 移动自」
- **全部文件**：整个工作副本的目录树表格，每一行显示状态、最后修改的版本、作者、修改时间、大小和类型；可以排序、拖动列宽、隐藏列；大目录按需读取，2 万个文件也能流畅滚动
- 选中一行，底部检查条显示路径、URL、最后一次提交、锁和 svn 属性，有改动时直接看差异
- 差异可以并排或行内显示；属性改动、二进制文件、超大文件单独处理；长差异只渲染看得见的部分
- 文件变化实时刷新（macOS FSEvents / Windows 文件监听），只重新检查改过的文件；大工作副本打开时先读 svn 自己的记录，几乎立刻显示

### 文件操作
- 改名（回车 / F2）、拖到目录上移动、删除，都用 `svn move` / `svn delete` 记录，保留历史；操作前存快照，可以撤销
- 在访达 / 资源管理器里直接改了名？OpenSvn 会认出「文件不见了、同目录多了一个内容相同的文件」，一键按改名修复，历史不断
- 忽略这个文件、所有同扩展名的文件或这个目录，写入前对照 `svn:ignore` 改动前后；也可以取消忽略
- 加锁（可写说明）、解锁、强制解锁；需要加锁的文件会提示，别人锁住时显示是谁、为什么
- 查看、添加、修改、删除 svn 属性（`svn:externals`、`svn:keywords`、`svn:eol-style` 等）
- 还原、加入版本控制、清理（cleanup）、删除未跟踪文件（移到废纸篓 / 回收站）

### 提交
- 按文件夹树勾选要提交的文件；也可以先把改动分成几组（changelist），按组提交
- 提交前检查（只在本机运行）：调试代码、疑似密钥、大文件、漏加的新文件
- 冲突、未跟踪、缺失的文件单独列出并写明原因；提交说明自动存草稿，可以从历史说明里选
- 显示真实进度；被服务器拒绝时分清是没有目录权限还是 pre-commit 钩子拒绝，钩子输出原样显示

### 更新与冲突
- 顶部提示服务器上有几个新版本、更新会改动多少文件，可以先看传入日志
- 更新前自动存快照，更新后可以撤销
- 文本冲突逐块选择（用我的 / 用服务器的 / 两边都留 / 手动编辑）；属性冲突、树冲突、二进制冲突各有处理方式，树冲突用中文说明发生了什么

### 时光机和贮藏
- **时光机**：还原、更新、删除、改名、合并、切换等操作前 OpenSvn 自动存快照，可以预览、整体或逐个文件恢复；保留时长和空间上限可以设置
- **贮藏**：把一部分改动先挪开，以后再拿回来；拿回时服务器版本变了会提示

### 分支
- 创建分支 / 标签、切换（可以撤销）
- 合并：把分支合并回 trunk、从 trunk 同步到分支、只挑某几个版本；合并前检查、预览将改动的文件，合并后可以撤销
- 合并被服务端拒绝时，合并结果留在工作副本里不丢，可以复制一段说明给管理员

### 历史
- 按关键词、作者、时间范围筛选；只看某个文件或目录的历史
- 每个版本的改动文件和差异；逐行追溯（blame）

### 服务端管理
- **这台电脑**：启动 / 停止 svnserve，新建仓库（可选标准目录），管理账号和组，编辑权限（保存前预览差异、校验语法、自动备份、可回滚），一步设置「保护分支」，安装「只允许管理员合并」的 pre-commit 钩子并自检，用表单设置全部 9 个钩子（谁、什么时间、能提交哪些目录，锁定限制，操作记录，群机器人通知）并可先试一下，hotcopy 备份和定时备份、恢复
- **远程服务器（SSH）**：用私钥或密码连接 Linux 服务器，同样管理仓库、账号、权限、钩子和备份；第一次连接核对主机指纹，指纹变了会拦下；口令和密码只存系统钥匙串；需要 sudo 的命令只显示，OpenSvn 不替你执行
- 从账号直接「以此账号连接客户端」检出仓库

### 工作副本和账号
- 侧栏管理多个工作副本，每个工作副本有自己的色调；可以打开本地已有的，也可以从服务器检出
- 登录时可以「记住密码」，由 svn 保存到系统钥匙串，OpenSvn 自己不保存；已保存的密码被拒绝时可以在登录框里直接清除
- 自签名证书显示指纹，由你选择仅本次信任或永久信任

### 其他
- 中文路径和中文提交说明统一按 UTF-8 处理
- 浅色、深色、跟随系统三种外观；颜色按用途统一，文字对比度达到 4.5:1 以上；支持减少透明度和减弱动态效果
- 启动时检测 svn：macOS 上装了 Homebrew 可以在应用里一键安装；没有找到时给出各系统的安装方法

## 安装

到 [Releases](https://github.com/HappyiOSYuan/OpenSvn/releases) 下载对应的安装包：

| 系统 | 文件 |
|---|---|
| macOS（Apple 芯片） | `OpenSvn-<版本>-mac-arm64.dmg` |
| macOS（Intel） | `OpenSvn-<版本>-mac-x64.dmg` |
| Windows 10 / 11（64 位） | `OpenSvn-<版本>-win-x64.exe` |

macOS 版需要 macOS 13 或更新的系统。

安装包没有经过 Apple 公证和 Windows 代码签名，第一次打开时系统会拦一下：

- **macOS**：把 OpenSvn 拖进「应用程序」后打开，如果提示无法验证开发者，到「系统设置 → 隐私与安全性」页面下方点「仍要打开」。也可以在终端执行 `xattr -dr com.apple.quarantine /Applications/OpenSvn.app` 后再打开。
- **Windows**：如果出现「Windows 已保护你的电脑」，点「更多信息 → 仍要运行」。

### 还需要安装 svn

OpenSvn 使用本机的 svn 命令行（1.8 及以上）：

- **macOS**：`brew install subversion`。装了 Homebrew 的话，OpenSvn 首次启动时可以直接帮你安装。
  - 从「访达」打开的应用读不到终端里的 PATH，所以 OpenSvn 只在 `/opt/homebrew/bin`、`/usr/local/bin`（Homebrew）和 `/opt/local/bin`（MacPorts）里找 svn
  - 用其他方式装的 svn（自己编译、conda 等）放在别的目录，需要在 OpenSvn 里手动指定 svn 的位置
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
- 远程服务端管理只在临时 SSH 服务器上测试过，还没有在真实的 Linux 服务器上验证。
- 还不能在应用里撤销已经提交的版本、把文件恢复到某个旧版本、比较任意两个版本，这些在 [docs/PLAN.md](docs/PLAN.md) 的下一阶段。
- 访达 / 资源管理器里的文件状态图标和自动更新要等有代码签名后再做；新版本需要到 Releases 下载。

## 许可

[AGPL-3.0](LICENSE)。`core/src/svn/` 中的部分代码改编自 [OrcaSVN](https://github.com/wustites/OrcaSVN)（MIT），见 [THIRD_PARTY_NOTICES.md](THIRD_PARTY_NOTICES.md)。
