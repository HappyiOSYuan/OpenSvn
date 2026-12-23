// Demo scenarios of the server pages (npm run dev:mock, ?scenario=srv-...). The data side is in serverData.ts.
import type { Router } from "vue-router";
import { useServerStore } from "../stores/server";
import { sshNode } from "./serverData";

export const serverScenarios: { name: string; board: string; theme?: "light" | "dark"; size?: [number, number] }[] = [
  { name: "srv-local", board: "服务端：本机概览，svnserve 运行中（DesignMockups/server local-win 的 macOS 版）" },
  { name: "srv-local-one", board: "服务端：本机概览，只有一个仓库" },
  { name: "srv-local-dark", board: "服务端：本机概览（深色）", theme: "dark" },
  { name: "srv-local-small", board: "服务端：本机概览（最小窗口）", size: [960, 600] },
  { name: "srv-local-stopped", board: "服务端：svnserve 已停止（local-stopped）" },
  { name: "srv-local-busy", board: "服务端：端口被占用（local-busy）" },
  { name: "srv-local-nf", board: "服务端：找不到 svnserve（local-nf）" },
  { name: "srv-local-setup", board: "服务端：第一次设置（local-setup）" },
  { name: "srv-local-conf", board: "服务端：更改端口或根目录（local-conf）" },
  { name: "srv-autostart", board: "服务端：登录后自动运行（local-autostart）" },
  { name: "srv-firewall", board: "服务端：防火墙放行（local-fw）" },
  { name: "srv-repo-info", board: "服务端：仓库概况（repo-info-local）" },
  { name: "srv-repo-info-dark", board: "服务端：仓库概况（深色）", theme: "dark" },
  { name: "srv-repo-stopped", board: "服务端：仓库页，svnserve 已停止（repo-stopped）" },
  { name: "srv-repo-new", board: "服务端：新建仓库（repo-new）" },
  { name: "srv-repo-new-dup", board: "服务端：新建仓库，重名（repo-new-dup）" },
  { name: "srv-repo-new-bad", board: "服务端：新建仓库，非法字符（repo-new-bad）" },
  { name: "srv-repo-del", board: "服务端：删除仓库（repo-del-typed）" },
  { name: "srv-acl", board: "服务端：用户与权限（acl-local）" },
  { name: "srv-acl-dark", board: "服务端：用户与权限（深色）", theme: "dark" },
  { name: "srv-acl-small", board: "服务端：用户与权限（最小窗口）", size: [960, 600] },
  { name: "srv-acl-user", board: "服务端：选中用户，多出实际权限列（acl-user）" },
  { name: "srv-acl-groups", board: "服务端：组与成员（group-sel）" },
  { name: "srv-acl-dirty", board: "服务端：权限有改动（acl-dirty）" },
  { name: "srv-acl-raw", board: "服务端：权限原文（acl-raw）" },
  { name: "srv-acl-raw-err", board: "服务端：权限原文有错（acl-raw-err）" },
  { name: "srv-acl-review", board: "服务端：保存权限审阅（acl-review）" },
  { name: "srv-acl-review-lock", board: "服务端：保存会锁死管理员，不能保存（acl-review-lock）" },
  { name: "srv-acl-review-other", board: "服务端：文件被别人改过（acl-review-other）" },
  { name: "srv-acl-saving", board: "服务端：保存中（acl-saving）" },
  { name: "srv-acl-rollback", board: "服务端：回滚到一份备份（acl-rollback）" },
  { name: "srv-acl-shared", board: "服务端：权限文件被多个仓库共用" },
  { name: "srv-acl-paths", board: "服务端：权限表，部分共用路径本仓库里没有" },
  { name: "srv-acl-paths-fail", board: "服务端：权限表，读不到仓库里的路径时全部列出" },
  { name: "srv-protect", board: "服务端：保护分支（protect）" },
  { name: "srv-user-add", board: "服务端：新建用户（user-add）" },
  { name: "srv-user-add-dup", board: "服务端：新建用户，重名（user-add-dup）" },
  { name: "srv-user-created", board: "服务端：已创建用户（user-created）" },
  { name: "srv-user-reset", board: "服务端：重置密码（user-reset）" },
  { name: "srv-user-del", board: "服务端：删除用户（user-del）" },
  { name: "srv-group-add", board: "服务端：新建组（group-add）" },
  { name: "srv-connect", board: "服务端：以此账号连接客户端（connect-new）" },
  { name: "srv-hook", board: "服务端：钩子，未安装（hook）" },
  { name: "srv-hook-dark", board: "服务端：钩子（深色）", theme: "dark" },
  { name: "srv-hook-install", board: "服务端：安装钩子审阅（hook-install）" },
  { name: "srv-hook-ok", board: "服务端：钩子已安装，自检通过（hook-ok）" },
  { name: "srv-hook-fail", board: "服务端：钩子自检没通过（hook-fail）" },
  { name: "srv-hook-uninstall", board: "服务端：卸载钩子（hook-uninstall）" },
  { name: "srv-hook-outdated", board: "服务端：合并检查脚本是旧版，受保护目录含中文" },
  { name: "srv-hook-sample", board: "服务端：钩子还是原样的 SVN 示例" },
  { name: "srv-hook-conflict", board: "服务端：保存钩子时文件被别人改过" },
  { name: "srv-hooks-full", board: "服务端：钩子总览，多数已启用" },
  { name: "srv-hooks-error", board: "服务端：钩子脚本出错" },
  { name: "srv-hooks-manual", board: "服务端：脚本被手工改过" },
  { name: "srv-hooks-unreadable", board: "服务端：部分钩子设置读不出来" },
  { name: "srv-hooks-empty", board: "服务端：还没有任何钩子" },
  { name: "srv-hooks-new", board: "服务端：新仓库，没有账号" },
  { name: "srv-hooks-many", board: "服务端：25 条目录规则" },
  { name: "srv-hooks-applyfail", board: "服务端：应用改动失败后重试" },
  { name: "srv-hooks-slow", board: "服务端：应用中" },
  { name: "srv-bak", board: "服务端：备份（bak）" },
  { name: "srv-bak-dark", board: "服务端：备份（深色）", theme: "dark" },
  { name: "srv-bak-small", board: "服务端：备份（最小窗口）", size: [960, 600] },
  { name: "srv-bak-running", board: "服务端：备份中（bak-running）" },
  { name: "srv-bak-failed", board: "服务端：备份失败（bak-failed）" },
  { name: "srv-bak-restore", board: "服务端：从备份恢复（bak-restore）" },
  { name: "srv-nodes", board: "服务端：两个远程节点，进「服务端」时都不连接" },
  { name: "srv-remote", board: "服务端：远程节点概览，systemd 运行中（srv-remote）" },
  { name: "srv-remote-dark", board: "服务端：远程节点概览（深色）", theme: "dark" },
  { name: "srv-remote-small", board: "服务端：远程节点概览（最小窗口）", size: [960, 600] },
  { name: "srv-remote-down", board: "服务端：远程节点连不上（node-down）" },
  { name: "srv-remote-repo", board: "服务端：远程节点的仓库概况（repo-info）" },
  { name: "srv-remote-del", board: "服务端：删除远程仓库（repo-del-remote）" },
  { name: "srv-remote-perm", board: "服务端：远程写入没有权限，给出命令（remote_permission）" },
  { name: "srv-remote-more", board: "服务端：节点更多菜单（250）" },
  { name: "srv-remote-conf", board: "服务端：连接设置（密码和口令留空表示不改）" },
  { name: "srv-node-add", board: "服务端：添加远程节点，私钥（node-add）" },
  { name: "srv-node-add-pw", board: "服务端：添加远程节点，密码（node-add-pw）" },
  { name: "srv-node-fp", board: "服务端：第一次连接，核对主机指纹（node-fp）" },
  { name: "srv-node-fp-changed", board: "服务端：主机指纹变了（node-fp-changed）" },
  { name: "srv-node-scan", board: "服务端：正在连接，四步检查（node-scan）" },
  { name: "srv-node-unreach", board: "服务端：连接失败，主机不可达（node-unreach）" },
  { name: "srv-node-auth", board: "服务端：连接失败，SSH 认证失败（node-auth）" },
  { name: "srv-node-nosvn", board: "服务端：连接失败，没有 svnadmin（node-nosvn）" },
  { name: "srv-loading", board: "服务端：概览读取中（骨架，对照 srv-local）" },
  { name: "srv-repo-loading", board: "服务端：仓库页读取中（骨架，对照 srv-repo-info）" },
  { name: "srv-acl-loading", board: "服务端：用户与权限读取中（骨架，对照 srv-acl）" },
  { name: "srv-hook-loading", board: "服务端：钩子读取中（骨架，对照 srv-hook）" },
  { name: "srv-bak-loading", board: "服务端：备份读取中（骨架，对照 srv-bak）" },
  { name: "srv-node-perm", board: "服务端：连接失败，没有权限读 conf（node-perm）" },
  { name: "srv-people", board: "服务端：账号与权限" },
  { name: "srv-people-dark", board: "服务端：账号与权限（深色）", theme: "dark" },
  { name: "srv-people-paths", board: "服务端：账号与权限，共用路径只有部分仓库有" },
  { name: "srv-people-small", board: "服务端：账号与权限（最小窗口）", size: [960, 600] },
  { name: "srv-people-stress", board: "服务端：账号与权限（200 账号、60 仓库、最长内容）" },
  { name: "srv-people-empty", board: "服务端：账号与权限，没有账号" },
  { name: "srv-people-error", board: "服务端：账号与权限读取失败" },
  { name: "srv-people-loading", board: "服务端：账号与权限读取中" },
  { name: "srv-verify", board: "服务端：仓库检查" },
  { name: "srv-verify-dark", board: "服务端：仓库检查（深色）", theme: "dark" },
  { name: "srv-verify-small", board: "服务端：仓库检查（最小窗口）", size: [960, 600] },
  { name: "srv-verify-slow", board: "服务端：仓库检查，检查一直进行中" },
];

const sleep = (ms: number) => new Promise((r) => window.setTimeout(r, ms));
async function waitFor(cond: () => unknown, ms = 4000) {
  for (let i = 0; i < ms / 20 && !cond(); i++) await sleep(20);
}

/** The remote scenarios: the dialogs of adding a node, and the pages of the 运营内网 node. */
async function runRemoteScenario(router: Router, name: string) {
  const sv = useServerStore();
  const base = `/server/${sshNode.id}`;
  const draft = { name: "运营内网", host: "10.20.8.14", sshPort: 22, user: "ops", auth: "key" as const, keyPath: "~/.ssh/id_ed25519", secret: "demo-passphrase", root: "" };
  if (name.startsWith("srv-node-")) {
    await router.push("/server/local");
    await waitFor(() => sv.loaded);
    if (name === "srv-node-add") sv.dlg = { kind: "nodeForm" };
    else if (name === "srv-node-add-pw") {
      sv.formSeed = { draft: { ...draft, auth: "password", keyPath: undefined, secret: "" }, edit: null };
      sv.dlg = { kind: "nodeForm" };
    } else void sv.addNode(draft);
    return;
  }
  const repo = ["srv-remote-repo", "srv-remote-del", "srv-remote-perm"].includes(name);
  await router.push(repo ? `${base}/repo/ops-console` : base);
  await waitFor(() => sv.loaded);
  if (name === "srv-remote-conf") sv.dlg = { kind: "nodeForm", edit: sshNode.id };
  if (name === "srv-remote-more") window.setTimeout(() => (document.querySelector(".bar .menu-btn:last-of-type button") as HTMLElement | null)?.click(), 300);
  if (!repo) return;
  await waitFor(() => sv.repoInfo);
  if (name === "srv-remote-del") sv.dlg = { kind: "delRepo" };
  if (name === "srv-remote-perm") {
    sv.tab = "acl";
    await waitFor(() => sv.users && sv.snapshot);
    await sv.setCell("/trunk", "@dev", "r");
    await sv.openReview();
    await sleep(200);
    void sv.saveAuthz();
  }
}

export async function runServerScenario(router: Router, name: string) {
  // Stays where the app starts: the test goes to 服务端 itself.
  if (name === "srv-nodes") return;
  const page = name.match(/^srv-(people|verify)/)?.[1];
  if (page) return void (await router.push(`/server/local/${page}`));
  if (name.startsWith("srv-sched") || name.startsWith("srv-dump")) {
    // Backup tab of a remote repository (srv-sched*), or a node overview (srv-dump*, `-local` for this computer).
    const node = name.startsWith("srv-dump") && name.includes("local") ? "local" : sshNode.id;
    const sv = useServerStore();
    await router.push(`/server/${node}`);
    await waitFor(() => sv.loaded && sv.repos.length);
    if (name.startsWith("srv-sched")) {
      await router.push(`/server/${node}/repo/${encodeURIComponent(sv.repos[0].name)}`);
      await waitFor(() => sv.repoInfo);
      sv.tab = "bak";
    }
    return;
  }
  if (name.startsWith("srv-remote") || name.startsWith("srv-node-")) return runRemoteScenario(router, name);
  const sv = useServerStore();
  if (name.endsWith("-loading")) {
    // Loading boards: the held command keeps the skeleton on screen.
    if (name === "srv-loading") return void (await router.push("/server/local"));
    await router.push("/server/local/repo/team-docs");
    if (name !== "srv-repo-loading") {
      await waitFor(() => sv.loaded);
      if (name !== "srv-acl-loading") await waitFor(() => sv.repoInfo);
      sv.tab = name === "srv-acl-loading" ? "acl" : name === "srv-hook-loading" ? "hook" : "bak";
    }
    return;
  }
  const inRepo = !["srv-local", "srv-local-one", "srv-local-stopped", "srv-local-busy", "srv-local-nf", "srv-local-setup", "srv-local-conf", "srv-autostart", "srv-firewall"].includes(name);
  await router.push(inRepo ? "/server/local/repo/team-docs" : "/server/local");
  await waitFor(() => sv.loaded);
  if (!inRepo) {
    if (name === "srv-local-conf") sv.dlg = { kind: "conf" };
    if (name === "srv-autostart") sv.dlg = { kind: "autostart" };
    if (name === "srv-firewall") sv.dlg = { kind: "firewall" };
    return;
  }
  await waitFor(() => sv.repoInfo);
  const tab = name.startsWith("srv-hook") ? "hook" : name.startsWith("srv-bak") ? "bak" : name.startsWith("srv-repo-info") || name === "srv-repo-stopped" || name.startsWith("srv-repo-") ? "info" : "acl";
  sv.tab = tab;
  await waitFor(() => sv.users && sv.snapshot);
  if (tab === "hook") await waitFor(() => sv.hook);
  if (tab === "bak") await waitFor(() => sv.backups.length);
  const dirtyTrunk = async () => sv.setCell("/trunk", "@dev", "r");
  switch (name) {
    case "srv-repo-new":
      sv.dlg = { kind: "newRepo", name: "coupon-rules" };
      break;
    case "srv-repo-new-dup":
      sv.dlg = { kind: "newRepo", name: "team-docs" };
      break;
    case "srv-repo-new-bad":
      sv.dlg = { kind: "newRepo", name: "优惠券 rules" };
      break;
    case "srv-repo-del":
      sv.dlg = { kind: "delRepo" };
      await sleep(300);
      (document.getElementById("dr-typed") as HTMLInputElement | null)?.dispatchEvent(new Event("input"));
      break;
    case "srv-acl-user":
      sv.selectPerson("lin.zy");
      break;
    case "srv-acl-groups":
      sv.peopleView = "groups";
      sv.selectPerson("@dev");
      break;
    case "srv-acl-dirty":
      await dirtyTrunk();
      break;
    case "srv-acl-raw":
      await sv.setRaw(true);
      break;
    case "srv-acl-raw-err":
      await sv.setRaw(true);
      await sv.setWorkText(sv.workText.replace("[/branches]\n@dev", "[/branches]\n@deve"));
      break;
    case "srv-acl-review":
    case "srv-acl-review-other":
      await dirtyTrunk();
      await sv.openReview();
      break;
    case "srv-acl-review-lock":
      await sv.setCell("/", "@admins", "r");
      await sv.openReview();
      break;
    case "srv-acl-saving":
      await dirtyTrunk();
      await sv.openReview();
      void sv.saveAuthz();
      break;
    case "srv-acl-rollback":
      const old = sv.backupsAuthz[1] ?? sv.backupsAuthz[0];
      await sv.openReview({ id: old.id, time: old.time });
      break;
    case "srv-protect":
      sv.dlg = { kind: "protect" };
      break;
    case "srv-user-add":
      sv.dlg = { kind: "userAdd" };
      break;
    case "srv-user-add-dup":
      sv.dlg = { kind: "userAdd" };
      await sleep(200);
      sv.dlg = { kind: "userAdd" };
      break;
    case "srv-user-created":
      sv.dlg = { kind: "userCreated", cred: { name: "he.qing", password: "Kp7-ruXe-29qL" }, groups: ["dev"] };
      break;
    case "srv-user-reset":
      sv.selectPerson("xu.jn");
      sv.dlg = { kind: "userReset", user: "xu.jn" };
      break;
    case "srv-user-del":
      sv.selectPerson("wang.lei");
      sv.dlg = { kind: "userDel", user: "wang.lei" };
      break;
    case "srv-group-add":
      sv.dlg = { kind: "groupAdd" };
      break;
    case "srv-connect":
      sv.dlg = { kind: "connect", user: "he.qing", password: "Kp7-ruXe-29qL" };
      break;
    case "srv-hook-install":
      sv.dlg = { kind: "hookInstall" };
      break;
    case "srv-hook-ok":
    case "srv-hook-fail":
      await sv.installHook();
      break;
    case "srv-hook-uninstall":
      await sv.installHook();
      sv.dlg = { kind: "hookUninstall" };
      break;
    case "srv-bak-running":
    case "srv-bak-failed":
      void sv.backupNow();
      break;
    case "srv-bak-restore":
      sv.dlg = { kind: "restore", entry: sv.backups[1] ?? sv.backups[0] };
      break;
  }
}
