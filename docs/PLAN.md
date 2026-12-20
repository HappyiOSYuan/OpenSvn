# OpenSvn：跨平台 SVN 客户端方案

> 版本 v0.2 · 2026-12-15（v0.1 → v0.2：写入已确认的决策，新增第 5.5 节「SVN 环境检测与安装」）
> 参考对象：OrcaSVN（MIT，Tauri + Rust + Vue 3）、Cornerstone（macOS 商业 SVN 客户端）

---

## 0. 已确认的决策（2026-12-15）

| # | 问题 | 决定 |
|---|---|---|
| 1 | 用户是谁 | 自己 + **有 Windows 同事**，跨平台是硬需求。没装 svn 时要能自动检测，并按系统帮用户装好（见 5.5） |
| 2 | 和 OrcaSVN 的关系 | **做法 B**：新项目，复用 OrcaSVN 的 Rust 底层（保留 MIT 版权声明），界面和交互重做 |
| 3 | AI | **暂不决定**。代码里预留 `ai/` 模块和设置项，P0 不实现，云端或本地以后再定 |
| 4 | 名字 | **OpenSvn** |
| 5 | 谁写代码 | **Sonnet 写代码**（Claude 子代理），Opus 负责规划、拆任务和审查 |
| 6 | 外壳（2026-12-16 改） | **Electron**（原 Tauri 2）。Rust 后端保留，编译成独立进程 `opensvn-core`，Electron 主进程通过标准输入输出（一行一个 JSON）调用；前端 Vue 不变 |
| 7 | 服务端管理（2026-12-19 加） | 客户端完成后再做，列为 **P3**（见第 6 节）。仓库账号和管理账号在概念、存储、鉴权上彻底分开 |

---

## 1. 目标

做一个 **macOS + Windows** 都能用的 SVN 桌面客户端：

- 日常体验对齐 Cornerstone（看变更 → 看 diff → 选择提交 → 更新 → 查历史）
- 补上现有工具的空白：**跨平台、按需求分组提交、操作可撤销、冲突可视化、AI 提交助手**
- 大仓库（10 万+ 文件，例如公司 trunk）打开和刷新要快

---

## 2. 第一性原理分析

先不看别人怎么做，从"SVN 客户端到底是什么"往回推。

### 2.1 不可再分的事实

| # | 基本事实 | 推论 |
|---|---|---|
| F1 | SVN 是集中式的。**真相只有两处**：服务器仓库，和本地工作副本里的 `.svn/wc.db`（SQLite）+ pristine 原始文件 | 客户端自己不需要存储"真相"，只做**观察和转发**。任何缓存都只能当"候选"，最终状态以 svn 判定为准 |
| F2 | 官方 `svn` 命令行是 Apache 维护、经过几十年验证的实现，并且 `status/log/info/diff/blame` 都支持 `--xml` | 不要自己实现 SVN 协议或 wc.db 写入。**调用 CLI + 解析 XML** 是成本最低、正确性最高的路线（OrcaSVN 已验证可行） |
| F3 | 判断"哪些文件改了"本质是：对每个受版本控制的文件做一次 `stat`（大小 + 修改时间），不一致再比较内容 | 大仓库的 `svn status` 慢（OrcaSVN 实测 11 万文件约 10–13 秒），**慢在遍历，不在 svn 本身**。提速的唯一办法是**少遍历**：让操作系统告诉我们哪些文件变了（macOS FSEvents / Windows USN），只对这些文件做定向 status |
| F4 | wc.db 里本来就记录了每个文件上次的大小和修改时间 | 进阶提速：只读打开 wc.db，自己 `stat` 对比，只把不一致的文件交给 svn 判定。不用启动 svn 进程，就能在 1 秒级拿到候选集 |
| F5 | 进程之间交换的只有 **字节**。svn 用进程的 locale 转换路径和提交信息 | 中文路径 / 中文提交说明出错是**编码问题**，不是功能问题：Mac/Linux 强制 `LC_ALL=*.UTF-8`，Windows 用声明了 UTF-8 代码页的 svn.exe，输出统一走 `--xml`（固定 UTF-8） |
| F6 | 用户使用版本控制的真实任务只有 5 个：**①我改了什么 ②把对的那部分交上去，并写清楚为什么 ③拿到别人的改动且不出错 ④出错了能恢复 ⑤这行代码是谁、为什么改的** | 功能清单以这 5 个任务为骨架，其余都是锦上添花 |
| F7 | 版本控制里代价最大的不是"慢"，而是**丢东西和交错东西**（误还原、误删、把调试代码提交上去、冲突处理错） | **安全优先于功能**：每个破坏性操作前自动做快照，可撤销；提交前自动检查 |
| F8 | 人对界面响应的感知阈值约 100ms | 先显示上次的缓存结果，后台再校正；所有 svn 调用都异步执行，不阻塞界面 |
| F9 | 写提交说明 = 把 diff 压缩成一段人话。这正是大模型最擅长的事 | AI 的第一个落点是**提交说明 + 提交前检查**，而不是"AI 帮你操作 SVN" |

### 2.2 由此推出的设计原则

1. **svn 是唯一权威**：自己不实现协议，缓存只产生候选，结果永远以 svn 输出为准。
2. **快 = 少扫**：文件系统事件 + wc.db 对比得到候选，再做定向 status。
3. **安全第一**：破坏性操作前先快照，可撤销；提交前做检查。
4. **以任务为中心组织界面**：围绕 F6 的 5 个任务设计页面，而不是把 svn 子命令逐个做成按钮。
5. **编码统一 UTF-8**：从进程启动环境开始解决，而不是出了问题再一个个修补。

### 2.3 反过来检验：这件事值不值得做

- **只做到 Cornerstone 的水平，就没人有理由切换过来。** 价值只来自差异点，所以 MVP 必须先把 F6 的 ①②③ 做到不输 Cornerstone，再用 ④ 和 AI 拉开差距。
- **跨平台真的需要吗？** 需要的前提是团队里有 Windows 用户。如果只有自己用，原生 SwiftUI 的体验会更好。本方案按"需要跨平台"来写，这是第 11 节第 1 个待确认问题。
- **自建还是 fork OrcaSVN？** OrcaSVN 已经做好了执行器、解析器、Windows 运行时和大仓库缓存（MIT 协议）。从第一性原理看，重复造这些轮子没有价值。建议**参考它的底层，或者直接复用底层代码；界面和交互重做**（见第 9 节）。

---

## 3. 竞品对比

| | Cornerstone | OrcaSVN | SnailSVN | TortoiseSVN | SmartSVN |
|---|---|---|---|---|---|
| 平台 | macOS | Win / Mac / Linux | macOS | Windows | 全平台（Java） |
| 价格 | 付费 / Setapp | 免费开源 MIT | Lite 免费 / Pro 付费 | 免费 | 付费 |
| 形态 | 原生应用 | Tauri 应用 | Finder 扩展 | 资源管理器扩展 | Java 应用 |
| 优点 | 原生、清爽，时间线、blame、比较都好用 | 类 Git 的工作区体验、贮藏、多工作区、大仓库优化、Windows 中文支持 | 在 Finder 右键里直接操作 | 功能最全，Windows 上的标杆 | 分支和合并强 |
| 短板 | 只有 Mac；界面偏旧；changelist 不好用；无 AI | **没有 Switch / Merge / Resolve**；Mac 不内置 svn；无 AI | 没有完整的工作区视图 | 只有 Windows | 界面笨重 |

**市场空白**：同时满足"跨平台 + 原生级体验 + 完整的冲突和合并 + 可撤销 + AI"的产品不存在。

---

## 4. 差异化定位

一句话：**像 Cornerstone 一样好用，像 Git 客户端一样安全，并且 Mac 和 Windows 都能用的 SVN 工具，自带 AI 提交助手。**

| 差异点 | 对应第一性原理 | 说明 |
|---|---|---|
| D1 跨平台 + 两端都内置 svn | F2、F5 | 比 OrcaSVN 多一步：macOS 也内置 svn，装好就能用 |
| D2 Changelist 一等公民 | F6② | 一个工作副本里同时改几个需求：拖动文件分组、按组提交、组可以命名并持久保存 |
| D3 操作可撤销（时光机） | F7 | revert、删除未跟踪文件、update 之前都自动保存补丁快照，一键恢复 |
| D4 冲突与合并可视化 | F6③ | 补上 OrcaSVN 缺失的 Resolve / Merge / Switch，做三方合并视图；树冲突用图示说明发生了什么 |
| D5 AI 提交助手 | F9 | 根据 diff 生成提交说明；提交前检查调试代码、密钥、大文件、未加入版本控制的新文件 |
| D6 大仓库秒开 | F3、F4、F8 | 先显示缓存，FSEvents/USN 增量刷新，进阶时直接对比 wc.db |

---

## 5. 技术架构

### 5.1 技术栈

| 层 | 选型 |
|---|---|
| 外壳 | Electron（主进程 TypeScript；Rust 后端为独立进程 `opensvn-core`） |
| 前端 | Vue 3 + Vite + TypeScript + Pinia；组件库用 Naive UI 或 shadcn-vue |
| Diff / 合并 | Monaco diff editor（三方合并也基于 Monaco） |
| 长列表 | TanStack Virtual |
| Rust | tokio（进程）、quick-xml + serde（解析）、notify（FSEvents / ReadDirectoryChangesW）、rusqlite（只读 wc.db）、keyring（存 AI Key）、reqwest（AI 请求） |

### 5.2 分层

```
Vue 3 前端
  views:  工作区 / 提交 / 历史 / Blame / 冲突 / 设置
  api/svn.ts → window.opensvn.invoke()
        │ Electron IPC（preload + contextBridge）
Electron 主进程（electron/）
  窗口、系统对话框、启动并守护 opensvn-core，转发请求和事件
        │ 标准输入输出，一行一个 JSON
Rust 独立进程 opensvn-core（core/）
  commands/        按方法名分发，只做参数校验和转发
  svn/executor     启动 svn 子进程（参考 OrcaSVN executor.rs）
  svn/parser       quick-xml 解析 status / log / info / blame
  svn/operations   checkout / update / commit / revert / resolve / merge / switch …
  svn/runtime      内置 svn 的解压和校验（Win + Mac）
  status/          缓存 + 文件监听 + wc.db 候选对比
  safety/          操作前快照（补丁 + 未跟踪文件备份），撤销栈
  ai/              提交说明生成、提交前检查；可切换云端 / 本地模型
```

### 5.3 照搬 OrcaSVN 的做法

- 每条命令都加 `--non-interactive`，密码用 `--password-from-stdin` 传
- Mac/Linux 子进程强制设置 `LC_ALL=en_US.UTF-8` / `C.UTF-8`
- `kill_on_drop` + 超时；Windows 加 `CREATE_NO_WINDOW`
- 检测"退出码为 0 但没有输出"（透明加密 / 防泄漏软件），报错而不是当成干净的工作副本
- Windows 内置 SlikSVN 1.14.5，修改清单声明 `activeCodePage=UTF-8`；`include_bytes!` 嵌入 exe，首次运行时解压并按 SHA-256 校验
- 贮藏 = `svn diff` 生成补丁保存 + `svn patch` 恢复

### 5.4 比 OrcaSVN 多做的

- **svn 环境检测 + 一键安装**（见 5.5），比 OrcaSVN 的「请自己确认 svn 可用」友好
- **wc.db 候选对比**（阶段 2）：只读打开 SQLite，按 `NODES` 表里记录的大小和时间对比磁盘。注意格式版本（1.8–1.14 是 format 31），版本不认识时自动退回到 `svn status`
- **FSEvents**（Mac）对应 OrcaSVN 只在 Windows 上做的 USN

### 5.5 SVN 环境检测与安装

**第一性原理**：用户要的不是"装 svn"，而是"打开应用就能用"。所以能内置的平台直接内置，不能内置的平台再检测并引导安装。

**启动时的检测顺序**（Rust `svn/locate.rs`）：

1. 用户在设置里手动指定的路径
2. 内置运行时（Windows）
3. 常见安装位置。**注意：从 Finder 或开始菜单启动的 GUI 应用拿不到终端里的 PATH**，必须主动查找：
   - macOS：`/opt/homebrew/bin/svn`（Apple 芯片的 Homebrew）、`/usr/local/bin/svn`（Intel 的 Homebrew）、`/opt/local/bin/svn`（MacPorts）、`/usr/bin/svn`
   - Windows：`C:\Program Files\TortoiseSVN\bin\svn.exe`、`C:\Program Files\SlikSvn\bin\svn.exe`、`C:\Program Files\Subversion\bin\svn.exe`
   - Linux：`/usr/bin/svn`、`/usr/local/bin/svn`
4. 用户登录 shell 的 PATH（macOS/Linux 执行 `$SHELL -lc 'command -v svn'` 获取）
5. 找到后运行 `svn --version --quiet`，**版本要求 ≥ 1.8**（wc.db format 31），低于 1.8 时提示升级

**找不到 svn 时，按系统引导安装**（安装向导页面）：

| 系统 | 做法 |
|---|---|
| **Windows** | **默认不需要安装**：照搬 OrcaSVN，内置 UTF-8 版 SlikSVN 1.14.5。只有用户坚持用外部 svn 时，才提供 `winget` 安装（具体包 ID 实现时再核实），或者引导安装 TortoiseSVN 并勾选 "command line client tools" |
| **macOS，已装 Homebrew** | 一键执行 `brew install subversion`，在应用内实时显示安装日志，完成后自动重新检测 |
| **macOS，没装 Homebrew** | 提供两个选项：① 引导安装 Homebrew（显示官方安装命令，复制后在终端执行，需要管理员密码，所以不在应用里静默执行）；② 安装 MacPorts。P2 阶段改成 macOS 也内置 svn，彻底不需要安装 |
| **Linux** | 识别发行版（读 `/etc/os-release`），显示对应命令：`apt install subversion` / `dnf install subversion` / `pacman -S subversion`，需要 sudo，所以只复制命令，不代为执行 |

**原则**：
- 需要管理员权限的安装，不在应用里静默执行，只给出命令或打开官方安装程序，让用户自己确认
- 不需要管理员权限的（`brew install`），可以在应用内一键执行，并显示完整日志
- 安装完成后自动重新检测，检测通过才进入主界面
- 检测结果在设置页里可以看到：svn 路径、版本、来源（内置 / Homebrew / 手动指定）

---

## 6. 功能清单与分期

### P0：MVP（达到能替代 Cornerstone 日常使用的水平）

| 任务（F6） | 功能 |
|---|---|
| ① 我改了什么 | 打开或检出工作副本；按"修改 / 新增 / 未跟踪 / 缺失 / 冲突"分类的状态列表；并排 diff |
| ② 交上去 | 勾选文件或目录提交；提交说明历史（AI 生成提交说明暂缓，2026-12-15 决定先不做） |
| ③ 拿到别人的改动 | Update；显示传入的日志（incoming log）；有冲突时标红并提示 |
| ⑤ 谁改的 | Log（按路径、作者、时间筛选；可从文件进入只看该文件 / 目录的历史）；Blame |
| 基础 | add / revert / cleanup；多工作区侧边栏；中文路径；浅色和深色主题 |
| 账号 | 连接服务器时按需弹出登录框（可记住密码，由 svn 存入系统钥匙串）；设置页「已保存的账号」：列出服务器 + 用户名，可逐条清除（2026-12-15 补入） |

### P1：差异化

- D2 Changelist 分组（拖动、命名、按组提交）
- D3 时光机：破坏性操作前快照 + 撤销
- D4 Resolve（使用我的 / 使用他们的 / 三方合并）、树冲突说明
- D5 提交前检查（调试代码、密钥、大文件、漏加的新文件）
- 贮藏（stash）
- D6 FSEvents / USN 增量刷新

### P2：进阶

- 提交之后（2026-12-20 加）：撤销某次提交（反向合并，预览、可撤销）、把文件恢复到某个版本、比较任意两个版本；更新到指定版本；服务器地址变更（relocate）；贮藏 / 时光机 / 分组统一说法和入口
- 对照 Cornerstone 4.1 补齐（2026-12-20 加，按顺序做，每项一个版本）：
  1. 差异增强：忽略空白 / 换行差异、显示不可见字符；差异里撤销单处改动；保存为补丁 / 应用补丁；外部比较工具（FileMerge、Kaleidoscope、Beyond Compare、P4Merge 等，冲突也可用外部工具解决）
  2. 仓库浏览器：仓库书签、不检出直接在服务器上新建目录 / 改名 / 移动 / 删除 / 复制；导入 / 导出（含从日志导出某版本）；检出深度与从工作副本中排除目录；工作副本内复制文件（svn copy）
  3. 能用性：旧格式工作副本一键升级；客户端证书；svn+ssh 连接说明
  4. 历史检索：本地缓存历史加速搜索；提交说明里的问题单号变成链接
  5. 图片对比、时间线、命令记录、在终端打开、快速查看
  不做：提交脚本、自定义属性表单（小众进阶需求）
- 更新前冲突预告（2026-12-20 用户要求，并入 2.5.0）：更新前列出「服务器改了、你本地也改了」的文件，逐个选择以本地为准 / 以服务器为准 / 更新后再看，更新按选择执行，先存时光机可撤销
- Merge（分支合并）、Switch、Branch / Tag 创建
  - 合并被服务端拒绝时（见 P3「分支合并权限」）：提交失败要分清是目录权限拒绝还是 pre-commit hook 拒绝，用中文说明原因并附 svn 原始报错（hook 的输出原样显示）；合并结果保留在工作副本里不丢，提示「请管理员合并」或撤销这次合并。提交清单里含 `svn:mergeinfo` 改动时标出来（客户端不知道服务端策略，只提示不拦截）。
- wc.db 候选对比实现秒开
- Finder / 资源管理器文件图标状态（Mac 用 Swift 写 FinderSync，Windows 写 Shell Overlay）——2026-12-19 推迟：两者都依赖代码签名，Windows 还要管理员注册 COM、和 TortoiseSVN 等共用 15 个 overlay 槽；有签名证书后再做
- AI：解释一段历史（"这个文件最近 3 个月为什么改了这么多"）、AI 冲突合并建议

### P3：服务端管理（客户端完成后再做，2026-12-19 列入；2026-12-20 v1.9.x 完成第 1、2、4 步后冻结范围，只修问题）

原则：**仓库账号和管理账号彻底分开，不混用**。
- **仓库账号**（checkout / update / commit 用，对应仓库 `passwd` 里的用户，按仓库地址 / realm 区分）：继续由 svn 自己保存（macOS 钥匙串、Windows 加密存储），OpenSvn 不另建账号表，设置页「已保存的账号」照旧读 `svn auth`。
- **管理账号**（建库、启停 svnserve、改 `authz` / `passwd`、备份）：只属于服务端管理，不拿仓库 `passwd` 当管理员登录表。服务端节点单独存（`server_nodes`：本机节点标 `local`；远程节点的 SSH 私钥或管理令牌放系统钥匙串）。
- 界面上「工作副本」只用仓库账号，「服务端管理」只用服务端节点权限。

分步（按顺序）：
1. **本机服务端**：`svnadmin create` 建库；启停 `svnserve`；在界面里管理仓库用户和 `authz` 权限；备份。本机管理员就是当前系统用户，不另设管理密码（可选加应用锁）。
   - `svnserve` 常驻（launchd / Windows 服务）和防火墙放行涉及系统权限，按第 5.5 节的原则由用户确认，不在应用里静默执行。
   - `svnserve` 的 `passwd` 是明文存储，界面要写清楚；评估改用 SASL。
2. **远程服务端（SSH 管理 Linux）**：管理凭证就是 SSH 账号 / 私钥。改 `authz` / `passwd` 要先备份、校验，再整体替换，避免改错一次把全组锁在外面。
3. **自研服务端代理 / 管理 API**（独立管理员账号表、角色、令牌）：工作量最大，前两步做完后再决定要不要做。（2026-12-19：暂不做，先做第 1、2、4 步）

4. **分支合并权限**（用户日常场景，2026-12-19 加）：普通人只能在各自分支和 trunk 的业务目录里提交，只有管理员能把 `branches/3.9` 这类分支合并到 `trunk`。分支合并在 svn 里就是 `svn merge` + `svn commit`，会改动目标根目录的 `svn:mergeinfo` 属性，服务端有两种拦法，界面都要支持：
   - **authz 目录权限**：管理员组对 `trunk` 根目录 `rw`；普通组对 `trunk` 根目录只有 `r`，对需要日常提交的子目录 `rw`（或对 `trunk` 整体只读）。合并要改根目录的 `svn:mergeinfo`，普通账号会被拦。界面提供「保护分支」：选目标目录（如 `/trunk`）和管理员组，自动生成这组规则，保存前预览差异、校验语法、备份旧文件、整体替换。要写明它的副作用：普通账号也改不了 `trunk` 根目录上的任何属性（例如 `svn:ignore`、`svn:externals`）。
   - **pre-commit hook**：普通账号对分支和 `trunk` 根目录都有 `rw` 时，authz 拦不住合并，改用 hook。OpenSvn 生成并安装 hook：用 `svnlook changed` / `svnlook propget -t <txn>` 对比事务和 HEAD 的 `svn:mergeinfo`（任何路径上的改动都算，包括只合并到子目录的 cherry-pick），再检查 `svnlook changed --copy-info` 里从其他分支复制进来的路径；命中时校验 `svnlook author` 是否在管理员名单，不在就拒绝并输出中文原因。hook 脚本按平台生成（Linux / macOS 用 sh，Windows 本机 svnserve 用 .bat 调 PowerShell），安装前备份原有 pre-commit（已有的 hook 要串联保留，不覆盖），安装后用一个测试事务自检。
   - 管理员名单只放在服务端（hook 同目录的配置文件或 authz 的管理员组），不放在客户端。
   - 客户端对应的提示见 P2 Merge。

便捷入口：在服务端建好仓库用户后，提供「以此账号连接客户端」：把账号交给 `svn checkout` 一次，由 svn 自己保存，不重复输密码。

---

## 7. 性能方案

| 场景 | 做法 | 目标 |
|---|---|---|
| 打开工作区 | 先显示上次的快照（≤24h），后台再校正 | 首屏 < 300ms |
| 刷新 | 文件监听拿到变化路径 → `svn status --xml -- <paths>` 定向查询 | 增量刷新 < 1s |
| 冷启动（应用关闭期间有改动） | 阶段 1：完整 status；阶段 2：wc.db 对比得到候选 → 定向 status | 10 万文件 < 3s |
| 日志 | `svn log --xml -l 100` 分页加载，滚动到底再加载 | 首屏 < 1s |
| 长列表 | 虚拟滚动 | 1 万行不卡 |

原则：**缓存和监听只产生候选，最终状态由 svn 判定**（F1）。

---

## 8. 安全、凭据与隐私

- **凭据**：沿用 svn 自己的认证缓存（Mac 用钥匙串、Windows 用 wincrypt），不另外保存 SVN 密码；首次登录时通过 stdin 传入
- **自签名证书**：首次连接时弹窗展示证书指纹，由用户确认，再用 `--trust-server-cert-failures` 放行
- **快照**：存放在 `应用数据目录/snapshots/<工作区哈希>/`，默认保留 7 天
- **AI 隐私（公司代码很重要）**：
  - 默认关闭，需要用户主动开启
  - 每次发送前，明确告诉用户会发送哪些文件的 diff
  - 支持本地模型（Ollama 等），代码不出本机
  - 支持按路径排除（比如配置文件和密钥目录永远不发送）
  - 云端默认使用 Claude（`claude-haiku-5-5` 写提交说明，追求速度和成本；`claude-sonnet-5-5` 做提交前检查）

---

## 9. 和 OrcaSVN 的关系：三种做法

| 做法 | 优点 | 缺点 |
|---|---|---|
| A. Fork OrcaSVN 后改 | 最快，底层现成 | 受限于它的界面结构；要持续合并上游更新 |
| **B. 新项目，复用它的 Rust 底层（executor / parser / runtime / 缓存），界面重做（推荐）** | 底层可靠，界面和交互完全由自己决定 | 前期要花时间理解它的缓存代码 |
| C. 完全从零写 | 完全可控 | 重复解决它已经踩过的坑（编码、加密软件、大仓库） |

MIT 协议允许复用，保留原版权声明即可。

---

## 10. 风险与对策

| 风险 | 对策 |
|---|---|
| macOS 打包 svn 的依赖和签名很麻烦 | 第一版用检测 + 安装向导（5.5）；macOS 内置 svn 放到 P2 |
| wc.db 格式随 svn 版本变化 | 只读、识别格式版本，不认识就退回 `svn status` |
| 公司透明加密软件导致 svn 没有输出 | 照搬 OrcaSVN 的空输出检测，并提示把应用加入白名单 |
| 合并和树冲突的边界情况多 | 只做常见场景，复杂情况给出明确提示，并提供"在终端中打开"的出口 |
| AI 泄露公司代码 | 默认关闭 + 发送前确认 + 支持本地模型 + 路径排除 |
| WebView 在两个平台上表现不一致 | Mac 和 Windows 都纳入 CI 构建；关键界面两端都截图验收 |

---

## 11. 里程碑

| 阶段 | 内容 | 预估 |
|---|---|---|
| M0 | 搭 Tauri 2 + Vue 3 骨架；移植 OrcaSVN 的 executor + parser；svn 环境检测与安装向导；能显示 status | 1 周 |
| M1 | P0 全部功能，Mac 可以日常使用 | 3–4 周 |
| M2 | Windows 内置运行时 + 中文路径验证 | 1–2 周 |
| M3 | P1 差异化功能 | 4–6 周 |
| M4 | P2 + 安装包 + 自动更新 | 视情况 |

---

## 12. 待确认问题

1. **AI**：云端还是本地模型、能否发送公司代码，确定后再开始做 D5。
2. **服务端管理（P3）**：Windows 上各 svn 发行版（SlikSVN、TortoiseSVN 命令行工具等）是否都带 `svnadmin` / `svnserve`，开工前要核实。
